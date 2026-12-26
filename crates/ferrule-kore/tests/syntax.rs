//! Parsing and printing KORE text.

use ferrule_kore::Error;
use ferrule_kore::syntax::{File, Pattern, PatternId, Patterns, Sort, parse_pattern};
use proptest::prelude::*;
use std::borrow::Cow;

/// A pattern as a tree of its own, to compare patterns from different tables.
#[derive(Clone, PartialEq, Debug)]
enum Model {
    Variable(&'static str, Sort<'static>),
    String(String),
    Application(&'static str, Vec<Sort<'static>>, Vec<Model>),
}

fn name() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec!["X", "Lbl'Unds'Map'Unds'", "\\and", "\\rewrites", "a-b", "import"])
}

fn sort() -> impl Strategy<Value = Sort<'static>> {
    let leaf = prop::sample::select(vec!["R", "SortInt"]).prop_flat_map(|name| {
        any::<bool>().prop_map(move |braces| Sort { name, args: braces.then(Vec::new) })
    });
    leaf.prop_recursive(2, 4, 2, |inner| {
        prop::collection::vec(inner, 1..3)
            .prop_map(|args| Sort { name: "SortMInt", args: Some(args) })
    })
}

fn model() -> impl Strategy<Value = Model> {
    let variable = prop::sample::select(vec!["VarX", "@Y"]);
    let leaf = prop_oneof![
        (variable, sort()).prop_map(|(name, sort)| Model::Variable(name, sort)),
        any::<String>().prop_map(Model::String),
    ];
    leaf.prop_recursive(5, 40, 4, |inner| {
        let sorts = prop::collection::vec(sort(), 0..3);
        (name(), sorts, prop::collection::vec(inner, 0..4))
            .prop_map(|(symbol, sorts, args)| Model::Application(symbol, sorts, args))
    })
}

fn add(patterns: &mut Patterns<'static>, model: &Model) -> PatternId {
    let pattern = match model.clone() {
        Model::Variable(name, sort) => Pattern::Variable { name, sort },
        Model::String(text) => Pattern::String(Cow::Owned(text)),
        Model::Application(symbol, sorts, args) => {
            let args = args.iter().map(|arg| add(patterns, arg)).collect();
            Pattern::Application { symbol, sorts, args }
        }
    };
    patterns.add(pattern, 0)
}

fn same(patterns: &Patterns, id: PatternId, model: &Model) -> bool {
    match (patterns.get(id), model) {
        (Pattern::Variable { name, sort }, Model::Variable(n, s)) => name == n && sort == s,
        (Pattern::String(text), Model::String(t)) => text == t,
        (
            Pattern::Application { symbol, sorts, args },
            Model::Application(model_symbol, model_sorts, model_args),
        ) => {
            symbol == model_symbol
                && sorts == model_sorts
                && args.len() == model_args.len()
                && args.iter().zip(model_args).all(|(&arg, model)| same(patterns, arg, model))
        }
        _ => false,
    }
}

proptest! {
    #[test]
    fn a_printed_pattern_parses_to_itself(model in model()) {
        let mut patterns = Patterns::default();
        let id = add(&mut patterns, &model);
        let text = patterns.print(id).to_string();
        let (parsed, root) = parse_pattern("test", &text).unwrap();
        prop_assert!(same(&parsed, root, &model), "{}", text);
        prop_assert_eq!(parsed.print(root).to_string(), text);
    }

    /// Text made of the pieces of KORE, in any order, must give a result or an error.
    #[test]
    fn no_text_crashes_the_parser(
        pieces in prop::collection::vec(prop::sample::select(PIECES.to_vec()), 0..30),
        noise in any::<String>(),
    ) {
        let text = pieces.concat() + &noise;
        let _ = File::parse("test", &text);
        let _ = parse_pattern("test", &text);
        let module = format!("[]\nmodule M\n{text}\nendmodule []");
        if let Ok(file) = File::parse("test", &module) {
            let printed = file.to_string();
            prop_assert_eq!(File::parse("test", &printed).unwrap().to_string(), printed);
        }
    }
}

const PIECES: &[&str] = &[
    "[",
    "]",
    "(",
    ")",
    "{",
    "}",
    ",",
    ":",
    ":=",
    " ",
    "\n",
    "/*",
    "*/",
    "//",
    "\"",
    "\\x4",
    "\\",
    "@",
    "module ",
    "endmodule ",
    "import ",
    "sort ",
    "hooked-sort ",
    "symbol ",
    "alias ",
    "where ",
    "axiom ",
    "claim ",
    "X",
    "S{}",
    "X:S{}",
    "f{}(X:S{})",
    "\\left-assoc{}(",
    "\\right-assoc{}(",
    "[]",
    "{}",
    "é",
];

const EXAMPLE: &str = r#"[top{}("a\nb")]

module A
  import B []
  sort SortA{} []
  hooked-sort SortInt{} [hook{}("INT.Int")]
  symbol f{S, T}(S, SortMInt{T}) : SortA{} [constructor{}()]
  alias g{}(SortA{}) : SortA{} where g{}(@X:SortA{}) := @X:SortA{} []
  axiom{R} \equals{SortA{}, R}(f{}(), X:SortA{}) []
  claim{} \top{SortA{}}() [trusted{}()]
endmodule []
"#;

#[test]
fn a_file_prints_as_it_was_written() {
    assert_eq!(File::parse("a.kore", EXAMPLE).unwrap().to_string(), EXAMPLE);
}

#[test]
fn comments_and_spaces_mean_nothing() {
    let spread = EXAMPLE.replace(' ', " /* a comment */ // and another\n\t");
    assert_eq!(File::parse("a.kore", &spread).unwrap().to_string(), EXAMPLE);
}

#[test]
fn associative_shorthand_is_written_out() {
    let check = |text: &str, expected: &str| {
        let (patterns, root) = parse_pattern("test", text).unwrap();
        assert_eq!(patterns.print(root).to_string(), expected);
    };
    check(r#"\left-assoc{}(f{}("a", "b", "c"))"#, r#"f{}(f{}("a", "b"), "c")"#);
    check(r#"\right-assoc{}(f{}("a", "b", "c"))"#, r#"f{}("a", f{}("b", "c"))"#);
    check(r#"\left-assoc{}(f{}("a"))"#, r#""a""#);
}

#[test]
fn a_very_deep_pattern_is_no_problem() {
    let depth = 200_000;
    let text = "f{}(".repeat(depth) + "\"x\"" + &")".repeat(depth);
    let (patterns, root) = parse_pattern("test", &text).unwrap();
    assert_eq!(patterns.print(root).to_string(), text);
}

#[test]
fn errors_name_the_place() {
    let check = |text: &str, line, column, message: &str| {
        let error = parse_pattern("a.kore", text).unwrap_err();
        let message = message.to_owned();
        assert_eq!(error, Error { file: "a.kore".to_owned(), line, column, message });
    };
    check("f{}(\n  é)", 2, 3, "unexpected character 'é'");
    check("f{}(\"é\" x)", 1, 9, "expected ')', found 'x'");
    check("f{}(\"abc)", 1, 5, "this string never ends");
    check("f{}(\"\\q\")", 1, 6, "this escape doesn't exist");
    check("f{}(\"\\ud800\")", 1, 6, "this isn't the code of a character");
    check("f{}(\"\\x+1\")", 1, 6, "this isn't the code of a character");
    check("f{}() /* x", 1, 7, "this comment never ends");
    check("f", 1, 2, "expected '{', found the end of the file");
    check("\\left-assoc{}(f{}())", 1, 1, "this needs a symbol with at least one argument");
    let deep = format!("X:{}", "S{".repeat(60));
    check(&deep, 1, 105, "this sort is nested too deeply");
}
