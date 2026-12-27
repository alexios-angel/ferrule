//! Claims that hold are proved, and claims that don't never are.

use ferrule_engine::{Engine, Limits};
use ferrule_front::compile_with;
use ferrule_kore::Definition;
use ferrule_prove::{Answer, Options, prove};
use proptest::prelude::*;
use proptest::{collection, sample};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn tests() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests")
}

/// The answers about every claim in a text, with the names of the trusted claims in brackets.
fn answers(text: &str, main: &str) -> Vec<String> {
    let read = |name: &str| fs::read_to_string(tests().join("k/imp").join(name));
    let compiled = compile_with("test.k", text, Some(main), read).unwrap();
    let engine = Engine::new(Definition::from_kore("test.k", compiled.kore()).unwrap()).unwrap();
    let limits = Limits { steps: 100_000, time: Duration::from_secs(60), memory: 256 << 20 };
    let solver = std::env::var_os("FERRULE_Z3").unwrap_or_else(|| "z3".into());
    let options = Options { solver: Path::new(&solver), limits };
    let (_, proofs) = prove(&engine, options, &mut || false);
    proofs.into_iter().map(|proof| shown(proof.answer, engine.definition())).collect()
}

fn shown(answer: Answer, definition: &Definition) -> String {
    let label = |claim: usize| definition.claims[claim].label.clone().unwrap_or_default();
    match answer {
        Answer::Trusted => "trusted".to_owned(),
        Answer::Proved { trusted } if trusted.is_empty() => "proved".to_owned(),
        Answer::Proved { trusted } => {
            format!("proved with {}", trusted.into_iter().map(label).collect::<Vec<_>>().join(", "))
        }
        Answer::GaveUp(why) => format!("gave up: {}", why.reason),
    }
}

/// The answers about claims on IMP programs.
fn imp(claims: &str) -> Vec<String> {
    answers(&format!("requires \"imp.k\"\nmodule TEST\n  imports IMP\n{claims}\nendmodule"), "TEST")
}

/// The answers about claims on a small language.
fn small(sentences: &str) -> Vec<String> {
    let text = format!(
        "module TEST\n  imports INT\n  imports BOOL\n  configuration <k> $PGM:KItem </k> <n> 0 </n>
  syntax KItem ::= \"a\" | \"b\" | \"c\" | \"d\" | f(Int)\n{sentences}\nendmodule"
    );
    answers(&text, "TEST")
}

/// A claim about the loop that adds the numbers up to `n`.
fn sum(n: &str, sum: &str, requires: &str) -> Vec<String> {
    imp(&format!(
        "claim <k> while (! (n <= 0)) {{ sum = sum + n; n = n + -1; }} => .K ...</k>
         <state> n |-> (N:Int => {n}) sum |-> (S:Int => {sum}) </state> {requires}"
    ))
}

#[test]
fn claims_about_loops_are_proved() {
    let text = fs::read_to_string(tests().join("proofs/imp-loops.k")).unwrap();
    let text = text.replace("../k/imp/", "");
    assert_eq!(answers(&text, "IMP-LOOPS"), ["proved"; 4]);
}

#[test]
fn wrong_claims_about_loops_arent_proved() {
    let right = "S +Int (N +Int 1) *Int N /Int 2";
    let requires = "requires N >=Int 0";
    assert_eq!(sum("0", right, requires), ["proved"]);
    let wrong = [
        sum("0", "S +Int N *Int N /Int 2", requires),
        sum("0", "(N +Int 1) *Int N /Int 2", requires),
        sum("1", right, requires),
        // For a negative number, the loop ends at once.
        sum("0", right, ""),
        sum("0", right, "requires N >=Int -1"),
    ];
    for answers in wrong {
        assert!(answers[0].starts_with("gave up: "), "{answers:?}");
    }
}

#[test]
fn an_answer_says_what_is_missing() {
    let answer = sum("1", "S +Int (N +Int 1) *Int N /Int 2", "requires N >=Int 0");
    assert_eq!(
        answer,
        ["gave up: it gets to where the claim says, but this can be wrong: 1 ==Int N"]
    );
}

#[test]
fn every_rule_that_fits_is_followed() {
    let rules = "rule a => b\n rule a => c\n rule b => d\n";
    assert_eq!(small(&format!("{rules} rule c => d claim <k> a => d </k>")), ["proved"]);
    let one_way = small(&format!("{rules} claim <k> a => d </k>"));
    assert_eq!(one_way, ["gave up: no rule fits before it gets to where the claim says"]);
}

#[test]
fn a_claim_needs_a_step_before_it_proves_itself() {
    let answers = small("claim <k> a => b </k>");
    assert_eq!(answers, ["gave up: no rule fits before it gets to where the claim says"]);
    // This one goes round and round, so it never gets to a wrong place.
    assert_eq!(small("rule a => b rule b => a claim <k> a => d </k>"), ["proved"]);
}

#[test]
fn a_proof_needs_the_proofs_of_the_claims_it_uses() {
    let rules = "rule a => b\n rule c => d\n";
    let wrong = "claim [wrong]: <k> b => c </k>";
    let answers = small(&format!("{rules} claim <k> a => d </k> {wrong}"));
    assert_eq!(answers[0], "gave up: it needs the claim 'wrong', which isn't proved");
    assert!(answers[1].starts_with("gave up: "));
    // An author can vouch for a claim, and the answer says so.
    let answers = small(&format!("{rules} claim <k> a => d </k> {wrong} [trusted]"));
    assert_eq!(answers, ["proved with wrong", "trusted"]);
}

#[test]
fn a_claim_is_only_used_where_its_condition_holds() {
    let rules = "rule f(N) => f(N -Int 1) requires N >Int 0\n rule f(N) => a requires N <=Int 0\n";
    let claim = |requires: &str| small(&format!("{rules} claim <k> f(N:Int) => a </k> {requires}"));
    assert_eq!(claim(""), ["proved"]);
    assert_eq!(claim("requires N >=Int 0"), ["proved"]);
    // It gets below 5, where this claim says nothing, and then goes on until the end.
    assert_eq!(claim("requires N >=Int 5"), ["proved"]);
    let endings = "claim <k> f(N:Int) => a </k> <n> 0 => 1 </n> requires N >=Int 0";
    assert!(small(&format!("{rules} {endings}"))[0].starts_with("gave up: "));
}

#[test]
fn conditions_afterwards_are_proved_and_used() {
    let half = |requires: &str| {
        imp(&format!(
            "claim <k> N:Int / 2 => ?Q:Int ...</k> {requires}
             ensures ?Q *Int 2 <=Int N andBool N <=Int ?Q *Int 2 +Int 1"
        ))
    };
    assert_eq!(half("requires N >=Int 0"), ["proved"]);
    // K rounds towards zero.
    assert!(half("")[0].starts_with("gave up: "));
    let first = "claim [first]: <k> a => f(?X:Int) </k> ensures ?X >Int 3";
    let second = |low: u32| {
        let rules = "rule a => f(4) rule b => a";
        small(&format!("{rules} {first} claim <k> b => f(?X:Int) </k> ensures ?X >Int {low}"))
    };
    assert_eq!(second(3), ["proved", "proved"]);
    // The rule itself would show this one, but the claim about `a` says less.
    assert_eq!(second(2), ["proved", "proved"]);
}

#[test]
fn what_might_have_been_the_end_says_nothing_about_later() {
    let rules = "rule f(N) => f(N -Int 1) requires N >Int 0\n rule f(N) => a requires N <=Int 0\n";
    let claim = |ensures: &str| {
        small(&format!("{rules} claim <k> f(N:Int) => f(?N) </k> requires N >Int 0 {ensures}"))
    };
    assert_eq!(claim("ensures ?N <=Int N"), ["proved"]);
    // From 3, it never gets to 5.
    assert!(claim("ensures ?N ==Int 5")[0].starts_with("gave up: "));
}

#[test]
fn a_division_needs_a_divisor() {
    let divide =
        |requires: &str| imp(&format!("claim <k> A:Int / B:Int => A /Int B ...</k> {requires}"));
    assert_eq!(divide("requires B =/=Int 0"), ["proved"]);
    assert!(divide("")[0].starts_with("gave up: "));
}

#[test]
fn what_isnt_supported_is_named() {
    let answers =
        imp("claim <k> n = 1; => .K ...</k> <state> STATE:Map => STATE [ n <- 1 ] </state>");
    assert!(answers[0].contains("STATE"), "{answers:?}");
    let answers =
        small("rule a => f(1 <<Int 3) rule f(N) => f(N <<Int 1) claim <k> f(N:Int) => b </k>");
    assert!(answers[0].contains("-LT--LT-"), "{answers:?}");
}

/// An expression about the numbers `N` and `S`.
#[derive(Clone, Debug)]
enum Expression {
    N,
    S,
    Number(i64),
    Two(&'static str, Box<[Expression; 2]>),
}

impl Expression {
    fn text(&self) -> String {
        match self {
            Expression::N => "N".to_owned(),
            Expression::S => "S".to_owned(),
            Expression::Number(number) => number.to_string(),
            Expression::Two(operation, args) => {
                format!("({} {operation} {})", args[0].text(), args[1].text())
            }
        }
    }

    fn value(&self, n: i64, s: i64) -> i64 {
        match self {
            Expression::N => n,
            Expression::S => s,
            Expression::Number(number) => *number,
            Expression::Two(operation, args) => {
                let (a, b) = (args[0].value(n, s), args[1].value(n, s));
                match *operation {
                    "+Int" => a.wrapping_add(b),
                    "-Int" => a.wrapping_sub(b),
                    "*Int" => a.wrapping_mul(b),
                    operation => unreachable!("{operation}"),
                }
            }
        }
    }
}

fn expression() -> impl Strategy<Value = Expression> {
    use Expression::{N, Number, S, Two};
    let leaf = prop_oneof![Just(N), Just(S), (-2i64..3).prop_map(Number)];
    let operations = sample::select(vec!["+Int", "-Int", "*Int"]);
    leaf.prop_recursive(2, 6, 2, move |inner| {
        (operations.clone(), inner.clone(), inner)
            .prop_map(|(operation, a, b)| Two(operation, Box::new([a, b])))
    })
}

/// A loop that puts `step` into S and counts N down to 0, and a guess about where it ends.
#[derive(Clone, Debug)]
struct Loop {
    step: Expression,
    least: i64,
    guess: Expression,
    /// If there is one, the claim says instead that N is this number at the start of a round.
    passes: Option<i64>,
}

fn guessed_loop() -> impl Strategy<Value = Loop> {
    use Expression::{N, Number, S, Two};
    let two = |operation, a, b| Two(operation, Box::new([a, b]));
    let any = (expression(), -1i64..2, expression());
    // Steps of the same size, with a guess that is right or nearly right.
    let line = (-2i64..3, -1i64..2, -2i64..3).prop_map(move |(size, least, guess)| {
        let far = two("*Int", N, Number(guess));
        (two("+Int", S, Number(size)), least, two("+Int", S, far))
    });
    let passes = prop_oneof![2 => Just(None), 1 => (-1i64..4).prop_map(Some)];
    (prop_oneof![any, line], passes).prop_map(|((step, least, guess), passes)| Loop {
        step,
        least,
        guess,
        passes,
    })
}

impl Loop {
    fn text(&self, name: usize) -> String {
        let Loop { step, least, .. } = self;
        let step = step.text();
        let (end, ensures) = match self.passes {
            None => (format!("h{name}({})", self.guess.text()), String::new()),
            Some(n) => (format!("g{name}(?N, ?_)"), format!("ensures ?N ==Int {n}")),
        };
        format!(
            "syntax KItem ::= g{name}(Int, Int) | h{name}(Int)
             rule g{name}(N, S) => g{name}(N -Int 1, {step}) requires N >Int 0
             rule g{name}(N, S) => h{name}(S) requires N <=Int 0
             claim <k> g{name}(N:Int, S:Int) => {end} </k>
               requires N >=Int {least} andBool S ==Int S {ensures}\n"
        )
    }

    fn is_right(&self) -> bool {
        let end = |mut n: i64, mut s: i64| {
            while n > 0 {
                (n, s) = (n - 1, self.step.value(n, s));
            }
            s
        };
        if let Some(passed) = self.passes {
            // It starts with each of these numbers, and counts down to 0 if it can.
            return (self.least..6).all(|n| (n.min(0)..=n).contains(&passed));
        }
        let mut starts = (self.least..6).flat_map(|n| (-3..4).map(move |s| (n, s)));
        starts.all(|(n, s)| end(n, s) == self.guess.value(n, s))
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 8, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn no_wrong_guess_about_a_loop_is_proved(loops in collection::vec(guessed_loop(), 12)) {
        let text: String = loops.iter().enumerate().map(|(name, it)| it.text(name)).collect();
        for (it, answer) in loops.iter().zip(small(&text)) {
            prop_assert!(answer != "proved" || it.is_right(), "{it:?} is wrong");
        }
    }
}
