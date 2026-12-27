//! Loads definitions that K has compiled.

use ferrule_kore::{Definition, Role, RuleKind};
use std::path::Path;

/// A definition that K wrote.
fn recorded(language: &str) -> Definition {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/k").join(language);
    let path = folder.join("definition.kore");
    let text = std::fs::read_to_string(&path).unwrap();
    Definition::from_kore(&path.to_string_lossy(), &text).unwrap_or_else(|error| panic!("{error}"))
}

/// The error that a definition gives, whose module holds this text on line 3 and after it.
fn error(sentences: &str) -> String {
    let text = format!("[]\nmodule TEST\n{sentences}\nendmodule []\n");
    match Definition::from_kore("test.kore", &text) {
        Ok(_) => panic!("it was accepted"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn definitions_from_k_can_be_loaded() {
    for (language, functions, rewrites) in
        [("imp", 100, 37), ("simple", 200, 162), ("kool", 200, 200)]
    {
        let definition = recorded(language);
        let count = |kind| definition.rules.iter().filter(|rule| rule.kind == kind).count();
        assert!(
            count(RuleKind::Equation) >= functions,
            "{language}: {}",
            count(RuleKind::Equation)
        );
        assert!(count(RuleKind::Rewrite) >= rewrites, "{language}: {}", count(RuleKind::Rewrite));
        assert!(definition.initializer.is_some(), "{language}");
        let place = |rule: &ferrule_kore::Rule| rule.origin.as_ref().map(|origin| origin.line);
        assert!(definition.rules.iter().any(|rule| place(rule) > Some(1)), "{language}");
    }
}

#[test]
fn a_symbol_knows_its_role() {
    let definition = recorded("simple");
    let role = |name: &str| definition.symbol(definition.find_symbol(name).unwrap()).role;
    assert_eq!(role("Lbl'-LT-'k'-GT-'{}"), Role::Constructor);
    assert_eq!(role("LblinitGeneratedTopCell{}"), Role::Function);
    assert_eq!(role("kseq{}"), Role::Constructor);
}

#[test]
fn errors_say_where_they_are() {
    let sort = "sort SortA{} []\n";
    let cases = [
        ("sort SortA{} []\nsort SortA{} []", "test.kore:4:", "declared twice"),
        ("sort SortA{} [strange{}()]", "test.kore:3:", "the attribute 'strange' isn't supported"),
        ("symbol a{}() : SortB{} []", "test.kore:3:", "unknown sort SortB{}"),
        (
            &format!(
                "{sort}symbol a{{}}(SortA{{}}) : SortA{{}} []\naxiom{{}} \\rewrites{{SortA{{}}}}(\\and{{SortA{{}}}}(a{{}}(), \\top{{SortA{{}}}}()), \\and{{SortA{{}}}}(a{{}}(), \\top{{SortA{{}}}}())) []"
            ),
            "test.kore:5:",
            "a{} needs 1 arguments, not 0",
        ),
        (
            &format!("{sort}axiom{{}} \\bottom{{SortA{{}}}}() []"),
            "test.kore:4:",
            "an axiom of this shape isn't supported",
        ),
        (&format!("{sort}claim{{}} \\top{{SortA{{}}}}() []"), "test.kore:4:", "a claim"),
        (
            &format!(
                "{sort}axiom{{}} \\implies{{SortA{{}}}}(\\top{{SortA{{}}}}(), \\equals{{SortA{{}}, SortA{{}}}}(X:SortA{{}}, X:SortA{{}})) [simplification{{}}(), comm{{}}()]"
            ),
            "test.kore:4:",
            "the attribute 'comm' isn't supported on a rule",
        ),
    ];
    for (sentences, place, message) in cases {
        let error = error(sentences);
        assert!(error.starts_with(place), "{error}");
        assert!(error.contains(message), "{error}");
    }
}

/// An error in a rule also names the line of the `.k` file that K compiled.
#[test]
fn errors_name_the_source_too() {
    let sentences = r#"sort SortA{} []
axiom{} \bottom{SortA{}}() [org'Stop'kframework'Stop'attributes'Stop'Source{}("Source(/work/a.k)"), org'Stop'kframework'Stop'attributes'Stop'Location{}("Location(12,3,12,40)")]"#;
    assert!(error(sentences).contains("(from /work/a.k:12)"), "{}", error(sentences));
}
