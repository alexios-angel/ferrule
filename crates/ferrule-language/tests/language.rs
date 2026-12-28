//! Loads languages in every way there is, and shares one between threads.

use ferrule_engine::{Input, Limits};
use ferrule_language::{Error, Language, Target};
use std::path::{Path, PathBuf};
use std::thread;

fn imp(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/k/imp").join(file)
}

/// How a program ends.
fn run(language: &Language, program: &str) -> String {
    let engine = &language.engine;
    let mut store = engine.definition().new_store();
    let program = language.parse(&mut store, "program", program, None).unwrap();
    let start = engine.start(&mut store, program, Input::Text("")).unwrap();
    let run = engine.run(&mut store, start, u64::MAX, Limits::default(), &mut || false).unwrap();
    language.show(&store, run.term)
}

#[test]
fn threads_share_a_language() {
    let language = Language::load(&imp("imp.k"), None).unwrap();
    let program =
        |n: u32| format!("int n, sum; n = {n}; while (!(n <= 0)) {{ sum = sum + n; n = n + -1; }}");
    let ends = || (100..130).map(|n| run(&language, &program(n))).collect::<Vec<_>>();
    let alone = ends();
    assert!(alone[0].contains("sum |-> 5050"), "{}", alone[0]);
    thread::scope(|scope| {
        let threads: Vec<_> = (0..4).map(|_| scope.spawn(ends)).collect();
        threads.into_iter().for_each(|thread| assert_eq!(thread.join().unwrap(), alone));
    });
}

#[test]
fn a_definition_can_have_its_own_numbers_or_none() {
    let lamp = "module LAMP\n syntax Lamp ::= \"on\" | \"off\"\n rule on => off\nendmodule";
    let lamp = Language::from_k("lamp.k", lamp, None).unwrap();
    assert!(run(&lamp, "on").contains("<k> off </k>"));
    let count = "module COUNT
        syntax Number ::= r\"[0-9]+\" [token]
        configuration <k> $PGM:Number </k> <last> 0 </last>
        rule <k> N:Number => .K </k> <last> _ => N </last>
    endmodule";
    let count = Language::from_k("count.k", count, None).unwrap();
    assert!(run(&count, "7").contains("<last> 7 </last>"));
}

#[test]
fn a_definition_can_require_what_comes_with_ferrule() {
    let text = "requires \"observe.k\"
    module OWN
        imports OBSERVE
        configuration <k> $PGM:Int </k>
        rule <k> N:Int => bigEndian ~> bits(N, 8) </k>
    endmodule";
    let own = Language::from_k("nowhere/own.k", text, None).unwrap();
    assert!(run(&own, "7").contains("<k> false ~> 7p8 </k>"));
    let store = &mut own.engine.definition().new_store();
    let said = own.rule(store, ["1", "2", ""]).unwrap_err().to_string();
    assert_eq!(said, "this definition doesn't say how to check rewrite rules");
    let missing = text.replace("observe.k", "missing.k");
    let said = problem(Language::from_k("nowhere/own.k", &missing, None));
    assert!(said.starts_with("nowhere/own.k:1:1: nowhere/missing.k: "), "{said}");
}

#[test]
fn a_message_has_the_syntax_of_the_language() {
    let text = "module HALF
        imports INT
        syntax Exp ::= Int | \"half\" \"of\" Exp [function]
        rule half of N:Int => N /Int 2 requires N %Int 2 ==Int 0
    endmodule";
    let language = Language::from_k("half.k", text, None).unwrap();
    let definition = language.engine.definition();
    let store = &mut definition.new_store();
    let odd = language.parse(store, "question", "half of 7", Some("Exp")).unwrap();
    let stop = language.engine.evaluate(store, odd, Limits::default(), &mut || false).unwrap_err();
    assert_eq!(stop.explain(definition, store).to_string(), "this has no value: half of 7");
}

/// What is said about a language that can't be loaded.
fn problem(language: Result<Language, Error>) -> String {
    language.err().expect("something is wrong here").to_string()
}

#[test]
fn a_problem_says_where_it_is() {
    let missing = imp("missing.k");
    let said = problem(Language::load(&missing, None));
    assert!(said.starts_with(&format!("{}: ", missing.display())), "{said}");
    let said = problem(Language::from_k(
        "a.k",
        "module A\n  syntax S ::= \"s\" [colour]\nendmodule",
        None,
    ));
    assert!(said.starts_with("a.k:2:"), "{said}");
    let said = problem(Language::from_kore("a.kore", "[]\nmodule A\n  sort\nendmodule []"));
    assert!(said.starts_with("a.kore:"), "{said}");
}

#[test]
fn a_definition_that_comes_with_ferrule_has_only_its_own_options() {
    let tree = |target| problem(Language::builtin("tree", &target));
    assert!(tree(Target::default()).contains("needs a language"));
    let basic = Target { language: Some("basic"), ..Target::default() };
    assert_eq!(
        tree(basic),
        "language=\"basic\" should be one of c, c-wrapv, cpp, rust, java, javascript"
    );
    let divides = Target { language: Some("c"), division: Some("traps"), ..Target::default() };
    assert!(tree(divides).contains("division= is for p-code"));
    let pointer = Target { pointer_size: 3, ..Target::default() };
    assert!(problem(Language::builtin("pcode", &pointer)).contains("2, 4 or 8"));
    assert!(problem(Language::builtin("basic", &Target::default())).contains("\"basic\""));
}
