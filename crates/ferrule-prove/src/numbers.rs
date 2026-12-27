//! Unknown integers and Booleans, and what is made of them.

use crate::fit::{Unlike, differences};
use ferrule_builtins::{Call, Outcome, Problem};
use ferrule_engine::Unknowns;
use ferrule_smt::Query;
use ferrule_term::{SortId, Store, TermId, View};
use num_bigint::Sign;
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

/// An operation on unknown values. In its texts, `$0` stands for the first argument.
struct Operation {
    hook: &'static str,
    /// What it is in SMT-LIB.
    formula: &'static str,
    /// What it is in K.
    shown: &'static str,
}

const fn operation(
    hook: &'static str,
    formula: &'static str,
    shown: &'static str,
) -> (Operation, bool) {
    (Operation { hook, formula, shown }, false)
}

const fn boolean(
    hook: &'static str,
    formula: &'static str,
    shown: &'static str,
) -> (Operation, bool) {
    (Operation { hook, formula, shown }, true)
}

/// Every operation on unknown integers and Booleans, and whether its result is a Boolean. Any other
/// needs known arguments.
///
/// The `div` of SMT-LIB leaves a remainder that is never negative. K's `/Int` drops the digits
/// behind the point instead.
const OPERATIONS: &[(Operation, bool)] = &[
    operation("INT.add", "(+ $0 $1)", "$0 +Int $1"),
    operation("INT.sub", "(- $0 $1)", "$0 -Int $1"),
    operation("INT.mul", "(* $0 $1)", "$0 *Int $1"),
    operation("INT.tdiv", "(ite (>= $0 0) (div $0 $1) (- (div (- $0) $1)))", "$0 /Int $1"),
    operation("INT.tmod", "(ite (>= $0 0) (mod $0 $1) (- (mod (- $0) $1)))", "$0 %Int $1"),
    operation("INT.ediv", "(div $0 $1)", "$0 divInt $1"),
    operation("INT.emod", "(mod $0 $1)", "$0 modInt $1"),
    operation("INT.min", "(ite (<= $0 $1) $0 $1)", "minInt($0, $1)"),
    operation("INT.max", "(ite (<= $0 $1) $1 $0)", "maxInt($0, $1)"),
    operation("INT.abs", "(abs $0)", "absInt($0)"),
    boolean("INT.eq", "(= $0 $1)", "$0 ==Int $1"),
    boolean("INT.ne", "(not (= $0 $1))", "$0 =/=Int $1"),
    boolean("INT.lt", "(< $0 $1)", "$0 <Int $1"),
    boolean("INT.le", "(<= $0 $1)", "$0 <=Int $1"),
    boolean("INT.gt", "(> $0 $1)", "$0 >Int $1"),
    boolean("INT.ge", "(>= $0 $1)", "$0 >=Int $1"),
    boolean("BOOL.not", "(not $0)", "notBool $0"),
    boolean("BOOL.and", "(and $0 $1)", "$0 andBool $1"),
    boolean("BOOL.or", "(or $0 $1)", "$0 orBool $1"),
    boolean("BOOL.implies", "(=> $0 $1)", "$0 impliesBool $1"),
    boolean("BOOL.xor", "(xor $0 $1)", "$0 xorBool $1"),
    boolean("BOOL.eq", "(= $0 $1)", "$0 ==Bool $1"),
    boolean("BOOL.ne", "(xor $0 $1)", "$0 =/=Bool $1"),
];

/// How long a text about one value may get. Behind that, only `...` is shown.
const LONGEST: usize = 200;

type Made = (usize, Vec<TermId>);

/// The unknown integers and Booleans of one proof.
pub(crate) struct Numbers {
    pub(crate) ints: SortId,
    pub(crate) booleans: SortId,
    /// The unknown that stands for each result, and the other way around.
    results: HashMap<Made, TermId>,
    made: HashMap<TermId, Made>,
    /// What holds on the path that is being followed.
    pub(crate) path: Vec<TermId>,
}

impl Numbers {
    pub(crate) fn new(ints: SortId, booleans: SortId) -> Numbers {
        let (results, made) = (HashMap::new(), HashMap::new());
        Numbers { ints, booleans, results, made, path: Vec::new() }
    }

    /// The sort of an integer or a Boolean, known or not.
    pub(crate) fn sort(&self, store: &Store, term: TermId) -> Option<SortId> {
        match store.view(term) {
            View::Int(_) => Some(self.ints),
            View::Bool(_) => Some(self.booleans),
            View::Unknown { sort, .. } => {
                Some(sort).filter(|sort| [self.ints, self.booleans].contains(sort))
            }
            _ => None,
        }
    }

    /// The result of an operation that is known by this name. Every argument is an integer or a
    /// Boolean, as the operation needs it.
    fn make(&mut self, store: &mut Store, hook: &str, args: &[TermId]) -> Option<TermId> {
        let place = OPERATIONS.iter().position(|(operation, _)| operation.hook == hook)?;
        let made = (place, args.to_vec());
        if let Some(&known) = self.results.get(&made) {
            return Some(known);
        }
        let sort = if OPERATIONS[place].1 { self.booleans } else { self.ints };
        // No variable of a claim has such a name.
        let term = store.unknown(sort, &format!("={}", self.made.len()), 0);
        self.results.insert(made.clone(), term);
        self.made.insert(term, made);
        Some(term)
    }

    pub(crate) fn not(&mut self, store: &mut Store, condition: TermId) -> TermId {
        match (condition, self.made.get(&condition)) {
            (TermId::TRUE, _) => TermId::FALSE,
            (TermId::FALSE, _) => TermId::TRUE,
            (_, Some((place, args))) if OPERATIONS[*place].0.hook == "BOOL.not" => args[0],
            _ => self.make(store, "BOOL.not", &[condition]).expect("it is in the table"),
        }
    }

    /// The condition that two integers or two Booleans are the same.
    pub(crate) fn equal(&mut self, store: &mut Store, a: TermId, b: TermId) -> TermId {
        let hook = if self.sort(store, a) == Some(self.ints) { "INT.eq" } else { "BOOL.eq" };
        self.make(store, hook, &[a, b]).expect("it is in the table")
    }

    fn both(&mut self, store: &mut Store, a: TermId, b: TermId) -> TermId {
        match (a, b) {
            (TermId::TRUE, other) | (other, TermId::TRUE) => other,
            (TermId::FALSE, _) | (_, TermId::FALSE) => TermId::FALSE,
            _ => self.make(store, "BOOL.and", &[a, b]).expect("it is in the table"),
        }
    }

    /// The condition that all of these hold.
    pub(crate) fn all(&mut self, store: &mut Store, conditions: &[TermId]) -> TermId {
        conditions.iter().fold(TermId::TRUE, |all, &next| self.both(store, all, next))
    }

    /// Whether two terms of any sort are the same.
    fn same(&mut self, store: &mut Store, a: TermId, b: TermId) -> Outcome {
        match differences(store, self, a, b, &mut |_, _| false) {
            Err(Unlike::Never) => Ok(TermId::FALSE),
            Err(Unlike::Unclear) => Err(Problem::Unknown),
            Ok(pairs) => {
                let equal = pairs.into_iter().map(|(a, b)| self.equal(store, a, b));
                let equal: Vec<TermId> = equal.collect();
                Ok(self.all(store, &equal))
            }
        }
    }

    /// A division by something that can be zero has a value only on some paths.
    fn check_divisor(&mut self, call: &mut Call) -> Result<(), Problem> {
        let divisor = call.args[1];
        if let View::Int(number) = call.store.view(divisor) {
            let is_zero = number.to_big().sign() == Sign::NoSign;
            return if is_zero { Err(Problem::Undefined) } else { Ok(()) };
        }
        let zero = call.store.small_int(0);
        let is_zero = self.equal(call.store, divisor, zero);
        match self.decide(call.store, is_zero) {
            Some(false) => Ok(()),
            Some(true) => Err(Problem::Undefined),
            None => Err(Problem::Depends(is_zero)),
        }
    }

    /// Asks for values for which all of `hold` are true, and at least one of `fail` isn't.
    pub(crate) fn question(&self, store: &Store, hold: &[TermId], fail: &[TermId]) -> Query {
        let mut text = String::new();
        for term in self.parts(hold.iter().chain(fail)) {
            let name = format!("v{}", term.0);
            let sort = if self.sort(store, term) == Some(self.ints) { "Int" } else { "Bool" };
            let line = match self.made.get(&term) {
                Some((place, args)) => {
                    let formula =
                        written(OPERATIONS[*place].0.formula, |at| formula(store, args[at]));
                    writeln!(text, "(define-fun {name} () {sort} {formula})")
                }
                None if matches!(store.view(term), View::Unknown { .. }) => {
                    writeln!(text, "(declare-const {name} {sort})")
                }
                None => Ok(()),
            };
            line.expect("a string takes everything");
        }
        let all = |terms: &[TermId]| {
            terms.iter().map(|&term| " ".to_owned() + &formula(store, term)).collect::<String>()
        };
        text += &format!("(assert (and true{}))\n", all(hold));
        text += &format!("(assert (not (and true{})))", all(fail));
        Query { text, wanted: Vec::new() }
    }

    /// Everything that these are made of. A term is made after its parts, and so has a larger
    /// number.
    fn parts<'t>(&self, terms: impl Iterator<Item = &'t TermId>) -> BTreeSet<TermId> {
        let mut open: Vec<TermId> = terms.copied().collect();
        let mut parts = BTreeSet::new();
        while let Some(term) = open.pop() {
            if parts.insert(term) {
                open.extend(self.made.get(&term).iter().flat_map(|(_, args)| args));
            }
        }
        parts
    }

    /// A value as K writes it.
    pub(crate) fn show(&self, store: &Store, term: TermId) -> String {
        let mut text = self.show_inside(store, term, LONGEST);
        if let Some(inside) = text.strip_prefix('(').and_then(|text| text.strip_suffix(')'))
            && self.made.contains_key(&term)
        {
            text = inside.to_owned();
        }
        text
    }

    fn show_inside(&self, store: &Store, term: TermId, longest: usize) -> String {
        let text = match (self.made.get(&term), store.view(term)) {
            _ if longest < 8 => return "...".to_owned(),
            (Some((place, args)), _) => {
                let part = |at: usize| self.show_inside(store, args[at], longest / 2);
                format!("({})", written(OPERATIONS[*place].0.shown, part))
            }
            (None, View::Int(number)) => number.to_big().to_string(),
            (None, View::Bool(value)) => value.to_string(),
            (None, View::Unknown { name, .. }) => match store.view(name) {
                View::String(name) => name.to_owned(),
                _ => "...".to_owned(),
            },
            _ => "...".to_owned(),
        };
        if text.len() > longest { "...".to_owned() } else { text }
    }
}

/// Puts the arguments into a text such as `(+ $0 $1)`.
fn written(text: &str, arg: impl Fn(usize) -> String) -> String {
    let mut done = text.replace("$0", &arg(0));
    if text.contains("$1") {
        done = done.replace("$1", &arg(1));
    }
    done
}

fn formula(store: &Store, term: TermId) -> String {
    match store.view(term) {
        View::Int(number) => {
            let number = number.to_big();
            let size = number.magnitude();
            if number.sign() == Sign::Minus { format!("(- {size})") } else { size.to_string() }
        }
        View::Bool(value) => value.to_string(),
        _ => format!("v{}", term.0),
    }
}

impl Unknowns for Numbers {
    fn apply(&mut self, hook: &'static str, call: &mut Call) -> Outcome {
        let args = call.args;
        let hook = match hook {
            "KEQUAL.eq" => return self.same(call.store, args[0], args[1]),
            "KEQUAL.ne" => {
                let same = self.same(call.store, args[0], args[1])?;
                return Ok(self.not(call.store, same));
            }
            // A path for each side is simpler than a value that can be either.
            "KEQUAL.ite" => return Err(Problem::Depends(args[0])),
            "BOOL.andThen" => "BOOL.and",
            "BOOL.orElse" => "BOOL.or",
            hook => hook,
        };
        let wanted = if hook.starts_with("BOOL.") { self.booleans } else { self.ints };
        if args.iter().any(|&arg| self.sort(call.store, arg) != Some(wanted)) {
            return Err(Problem::Unknown);
        }
        match hook {
            "BOOL.not" => return Ok(self.not(call.store, args[0])),
            "BOOL.and" => return Ok(self.both(call.store, args[0], args[1])),
            "INT.tdiv" | "INT.tmod" | "INT.ediv" | "INT.emod" => self.check_divisor(call)?,
            _ => {}
        }
        self.make(call.store, hook, args).ok_or(Problem::Unknown)
    }

    fn decide(&mut self, store: &Store, condition: TermId) -> Option<bool> {
        if let View::Bool(value) = store.view(condition) {
            return Some(value);
        }
        if self.path.contains(&condition) {
            return Some(true);
        }
        let not = OPERATIONS.iter().position(|(operation, _)| operation.hook == "BOOL.not");
        let opposite = match self.made.get(&condition) {
            Some((place, args)) if Some(*place) == not => Some(args[0]),
            _ => self.results.get(&(not?, vec![condition])).copied(),
        };
        opposite.is_some_and(|opposite| self.path.contains(&opposite)).then_some(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrule_smt::{Answer, Solver};
    use std::path::PathBuf;
    use std::time::Duration;

    /// Z3 has to understand every operation as the engine computes it.
    #[test]
    fn z3_computes_the_same() {
        let mut store = Store::new();
        let mut numbers = Numbers::new(SortId(0), SortId(1));
        let facts = facts(&mut store, &mut numbers);
        assert!(facts.len() > 3000, "{} facts", facts.len());
        let program = std::env::var_os("FERRULE_Z3").map_or_else(|| "z3".into(), PathBuf::from);
        let mut solver = Solver::new(&program, 512);
        let mut hold = |facts: &[TermId]| {
            let question = numbers.question(&store, &[], facts);
            let answer = solver.ask(&question, 10_000_000, Duration::from_secs(60), &mut || false);
            answer.unwrap() == Answer::Never
        };
        if !hold(&facts) {
            let wrong = facts.iter().filter(|&&fact| !hold(&[fact]));
            let wrong: Vec<String> = wrong.map(|&fact| numbers.show(&store, fact)).collect();
            panic!("Z3 disagrees with {wrong:?}");
        }
    }

    /// What the engine says about every operation and some small arguments.
    fn facts(store: &mut Store, numbers: &mut Numbers) -> Vec<TermId> {
        let small: Vec<TermId> = (-7..=7).map(|number| store.small_int(number)).collect();
        let mut facts = Vec::new();
        for (Operation { hook, formula, .. }, _) in OPERATIONS {
            let is_boolean = hook.starts_with("BOOL.");
            let values = if is_boolean { &[TermId::TRUE, TermId::FALSE][..] } else { &small };
            // Some operations have only one argument.
            let seconds: Vec<&[TermId]> =
                if formula.contains("$1") { values.chunks(1).collect() } else { vec![&[]] };
            for (first, second) in values.iter().flat_map(|a| seconds.iter().map(move |b| (a, b))) {
                facts.extend(fact(store, numbers, hook, &[&[*first], *second].concat()));
            }
        }
        facts
    }

    /// That an operation gives what the engine says. A division by zero gives nothing, and Z3 is
    /// never asked about one.
    fn fact(
        store: &mut Store,
        numbers: &mut Numbers,
        hook: &str,
        args: &[TermId],
    ) -> Option<TermId> {
        let builtin = ferrule_builtins::find(hook).unwrap();
        let call = &mut Call { store, args, sort: SortId(0), width: 0, names: &[] };
        let result = (builtin.run)(call).ok()?;
        let asked = numbers.make(store, hook, args).unwrap();
        Some(numbers.equal(store, asked, result))
    }
}
