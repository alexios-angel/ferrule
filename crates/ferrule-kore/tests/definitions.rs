//! Loads definitions, prints terms and reads them back.

use ferrule_kore::{Definition, Role, RuleKind};
use ferrule_term::{Collection, Store, TermId, View};
use num_bigint::{BigInt, BigUint};
use proptest::prelude::*;
use std::path::Path;
use std::sync::{Arc, LazyLock};

/// The text of a definition that K wrote.
fn recorded_text(language: &str) -> String {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/k").join(language);
    std::fs::read_to_string(folder.join("definition.kore")).unwrap()
}

fn recorded(language: &str) -> Definition {
    let definition = Definition::from_kore("definition.kore", &recorded_text(language));
    definition.unwrap_or_else(|error| panic!("{error}"))
}

fn above(definition: &Definition) -> Store {
    Store::above(Arc::clone(&definition.store))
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
        [("imp", 100, 37), ("simple", 200, 162), ("kool", 200, 200), ("builtins", 100, 150)]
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
    }
}

/// K notes where the author wrote a rule. The rules that it adds are only in the KORE text.
#[test]
fn every_rule_has_a_place() {
    let text = recorded_text("imp");
    let lines: Vec<&str> = text.lines().collect();
    let rules = recorded("imp").rules;
    let (added, written): (Vec<_>, Vec<_>) =
        rules.iter().partition(|rule| rule.origin.file == "definition.kore");
    assert!(added.len() > 10 && written.len() > 100, "{} {}", added.len(), written.len());
    for rule in added {
        let line = lines[rule.origin.line as usize - 1];
        assert!(line.trim_start().starts_with("axiom"), "{line}");
    }
    assert!(written.iter().any(|rule| rule.origin.file.ends_with("imp.k")));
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
        (
            r#"hooked-sort SortSet{} [hook{}("SET.Set"), unit{}(none{}())]
hooked-symbol none{}(SortSet{}) : SortSet{} [hook{}("SET.unit")]"#,
            "test.kore:3:",
            "none isn't the 'unit' of this sort",
        ),
        (&format!("{sort}claim{{}} \\top{{SortA{{}}}}() []"), "test.kore:4:", "of this shape"),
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

#[test]
fn terms_with_the_wrong_sort_are_refused() {
    let definition = recorded("imp");
    let store = &mut above(&definition);
    let mut error =
        |text: &str| definition.parse_term(store, "term", text).unwrap_err().to_string();
    for (text, message) in [
        ("kseq{}(dotk{}(), dotk{}())", "expected a SortKItem{}, found a SortK{}"),
        (r#"\dv{SortInt{}}("twelve")"#, "isn't a SortInt{}"),
        (r#"\dv{SortBool{}}("maybe")"#, "isn't a SortBool{}"),
        ("nothing{}()", "there is no symbol nothing{}"),
        (r#"inj{SortInt{}, SortBool{}}(\dv{SortInt{}}("1"))"#, "expected a SortBool{}"),
    ] {
        let error = error(text);
        assert!(error.starts_with("term:1:") && error.contains(message), "{error}");
    }
}

/// A value of any kind, or something that holds more of them.
#[derive(Clone, Debug)]
enum Value {
    Bool(bool),
    Int(Vec<u8>),
    Bits(u32, Vec<u8>),
    String(String),
    Bytes(Vec<u8>),
    Word(String),
    Unknown(u8),
    List(Vec<Value>),
    Set(Vec<Value>),
    Map(Vec<(Value, Value)>),
}

fn value() -> impl Strategy<Value = Value> {
    let bytes = || prop::collection::vec(any::<u8>(), 0..20);
    let leaf = prop_oneof![
        any::<bool>().prop_map(Value::Bool),
        bytes().prop_map(Value::Int),
        (prop::sample::select(vec![8, 12, 64, 128]), bytes())
            .prop_map(|(width, bytes)| Value::Bits(width, bytes)),
        any::<String>().prop_map(Value::String),
        bytes().prop_map(Value::Bytes),
        any::<String>().prop_map(Value::Word),
        (0..5u8).prop_map(Value::Unknown),
    ];
    leaf.prop_recursive(3, 30, 5, |inner| {
        let some = prop::collection::vec(inner.clone(), 0..5);
        prop_oneof![
            some.clone().prop_map(Value::List),
            some.prop_map(Value::Set),
            prop::collection::vec((inner.clone(), inner), 0..5).prop_map(Value::Map),
        ]
    })
}

static VALUES: LazyLock<Definition> =
    LazyLock::new(|| Definition::from_kore("values.kore", include_str!("values.kore")).unwrap());

fn build(store: &mut Store, value: &Value) -> TermId {
    let sort = |name: &str| VALUES.find_sort(name).unwrap();
    match value {
        Value::Bool(value) => TermId::from_bool(*value),
        Value::Int(bytes) => store.int(&BigInt::from_signed_bytes_le(bytes)),
        Value::Bits(width, bytes) => store.bits(*width, &BigUint::from_bytes_le(bytes)),
        Value::String(text) => store.string(text),
        Value::Bytes(bytes) => store.bytes(bytes),
        Value::Word(text) => store.token(sort("SortId{}"), text),
        Value::Unknown(name) => store.unknown(sort("SortKItem{}"), &format!("VarX{name}"), 0),
        Value::List(items) => {
            let items: Vec<TermId> = items.iter().map(|item| build(store, item)).collect();
            store.list(sort("SortList{}"), &items)
        }
        Value::Set(items) => {
            let empty = store.empty_set(sort("SortSet{}"));
            items.iter().fold(empty, |set, item| {
                let item = build(store, item);
                store.insert_item(collection(store, set), item)
            })
        }
        Value::Map(entries) => {
            let empty = store.empty_map(sort("SortMap{}"));
            entries.iter().fold(empty, |map, (key, value)| {
                let (key, value) = (build(store, key), build(store, value));
                store.insert_entry(collection(store, map), key, value)
            })
        }
    }
}

fn collection(store: &Store, term: TermId) -> Collection {
    match store.view(term) {
        View::Set(collection) | View::Map(collection) => collection,
        other => panic!("neither a set nor a map: {other:?}"),
    }
}

proptest! {
    #[test]
    fn a_printed_term_reads_back_as_itself(value in value()) {
        let store = &mut above(&VALUES);
        let term = build(store, &value);
        let text = VALUES.print(store, term).to_string();
        prop_assert_eq!(VALUES.parse_term(store, "printed", &text).unwrap(), term, "{}", text);
    }
}
