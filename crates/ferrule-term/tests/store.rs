//! Compares a store with a plain model of the same terms.

use ferrule_term::{Collection, SortId, Store, SymbolId, TermId, View};
use num_bigint::{BigInt, BigUint};
use proptest::prelude::*;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A term as an ordinary Rust value.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Model {
    Bool(bool),
    Int(BigInt),
    Bits(u32, BigUint),
    String(String),
    Bytes(Vec<u8>),
    Token(u32, String),
    Unknown(u32, String, u32),
    App(u32, Vec<Model>),
    List(u32, Vec<Model>),
    Set(u32, BTreeSet<Model>),
    Map(u32, BTreeMap<Model, Model>),
}

fn model() -> impl Strategy<Value = Model> {
    let leaf = prop_oneof![
        any::<bool>().prop_map(Model::Bool),
        prop_oneof![-3i128..3, any::<i128>()].prop_map(|value| Model::Int(value.into())),
        (prop_oneof![1u32..5, 60u32..70, 120u32..140], any::<u128>()).prop_map(|(width, value)| {
            Model::Bits(width, BigUint::from(value) % (BigUint::from(1u32) << width))
        }),
        "[abé]{0,2}".prop_map(Model::String),
        prop::collection::vec(0u8..3, 0..3).prop_map(Model::Bytes),
        (0u32..2, "[ab]{1,2}").prop_map(|(sort, text)| Model::Token(sort, text)),
        (0u32..2, "[ab]", 0u32..2).prop_map(|(sort, name, w)| Model::Unknown(sort, name, w)),
    ];
    leaf.prop_recursive(4, 40, 5, |inner| {
        let sort = 0u32..2;
        prop_oneof![
            (0u32..3, prop::collection::vec(inner.clone(), 0..4))
                .prop_map(|(symbol, args)| Model::App(symbol, args)),
            (sort.clone(), prop::collection::vec(inner.clone(), 0..4))
                .prop_map(|(sort, items)| Model::List(sort, items)),
            (sort.clone(), prop::collection::btree_set(inner.clone(), 0..5))
                .prop_map(|(sort, items)| Model::Set(sort, items)),
            (sort, prop::collection::btree_map(inner.clone(), inner, 0..5))
                .prop_map(|(sort, entries)| Model::Map(sort, entries)),
        ]
    })
}

fn build(store: &mut Store, model: &Model) -> TermId {
    match model {
        Model::Bool(value) => TermId::from_bool(*value),
        Model::Int(value) => store.int(value),
        Model::Bits(width, value) => store.bits(*width, value),
        Model::String(text) => store.string(text),
        Model::Bytes(bytes) => store.bytes(bytes),
        Model::Token(sort, text) => store.token(SortId(*sort), text),
        Model::Unknown(sort, name, width) => store.unknown(SortId(*sort), name, *width),
        Model::App(symbol, args) => {
            let args: Vec<TermId> = args.iter().map(|arg| build(store, arg)).collect();
            store.app(SymbolId(*symbol), &args)
        }
        Model::List(sort, items) => {
            let items: Vec<TermId> = items.iter().map(|item| build(store, item)).collect();
            store.list(SortId(*sort), &items)
        }
        Model::Set(sort, items) => {
            let mut set = store.empty_set(SortId(*sort));
            for item in items {
                let item = build(store, item);
                set = store.insert_item(collection(store, set), item);
            }
            set
        }
        Model::Map(sort, entries) => {
            let mut map = store.empty_map(SortId(*sort));
            for (key, value) in entries {
                let (key, value) = (build(store, key), build(store, value));
                map = store.insert_entry(collection(store, map), key, value);
            }
            map
        }
    }
}

fn collection(store: &Store, term: TermId) -> Collection {
    match store.view(term) {
        View::Set(collection) | View::Map(collection) => collection,
        other => panic!("neither a set nor a map: {other:?}"),
    }
}

fn text(store: &Store, term: TermId) -> String {
    match store.view(term) {
        View::String(text) => text.to_owned(),
        other => panic!("not text: {other:?}"),
    }
}

fn read(store: &Store, term: TermId) -> Model {
    let read_all = |items: &[TermId]| items.iter().map(|&item| read(store, item)).collect();
    match store.view(term) {
        View::Bool(value) => Model::Bool(value),
        View::Int(value) => Model::Int(value.to_big().into_owned()),
        View::Bits(bits) => Model::Bits(bits.width, bits.unsigned()),
        View::String(text) => Model::String(text.to_owned()),
        View::Bytes(bytes) => Model::Bytes(bytes.to_vec()),
        View::Token { sort, text: word } => Model::Token(sort.0, text(store, word)),
        View::Unknown { sort, name, width } => Model::Unknown(sort.0, text(store, name), width),
        View::App { symbol, args } => Model::App(symbol.0, read_all(args)),
        View::List { sort, items } => Model::List(sort.0, read_all(items)),
        View::Set(set) => {
            let items = store.items(set).into_iter().map(|item| read(store, item));
            Model::Set(set.sort.0, items.collect())
        }
        View::Map(map) => {
            let entries = store.entries(map).into_iter();
            let entries = entries.map(|(key, value)| (read(store, key), read(store, value)));
            Model::Map(map.sort.0, entries.collect())
        }
    }
}

fn has_unknowns(model: &Model) -> bool {
    match model {
        Model::Unknown(..) => true,
        Model::App(_, parts) | Model::List(_, parts) => parts.iter().any(has_unknowns),
        Model::Set(_, items) => items.iter().any(has_unknowns),
        Model::Map(_, entries) => entries.iter().any(|(k, v)| has_unknowns(k) || has_unknowns(v)),
        _ => false,
    }
}

/// The same with a number for each unknown. `None` if a set or map gets smaller by that.
fn filled(model: &Model) -> Option<Model> {
    let all = |parts: &[Model]| parts.iter().map(filled).collect::<Option<Vec<Model>>>();
    Some(match model {
        Model::Unknown(_, _, 0) => Model::Int(BigInt::from(1)),
        Model::Unknown(_, _, width) => Model::Bits(*width, BigUint::from(1u32)),
        Model::App(symbol, args) => Model::App(*symbol, all(args)?),
        Model::List(sort, items) => Model::List(*sort, all(items)?),
        Model::Set(sort, items) => {
            let new: BTreeSet<Model> = items.iter().map(filled).collect::<Option<_>>()?;
            (new.len() == items.len()).then_some(Model::Set(*sort, new))?
        }
        Model::Map(sort, entries) => {
            let new = entries.iter().map(|(key, value)| Some((filled(key)?, filled(value)?)));
            let new: BTreeMap<Model, Model> = new.collect::<Option<_>>()?;
            (new.len() == entries.len()).then_some(Model::Map(*sort, new))?
        }
        other => other.clone(),
    })
}

proptest! {
    #[test]
    fn unknowns_can_be_replaced_everywhere(a in model(), b in model()) {
        let mut store = Store::new();
        let [at_a, at_b] = [&a, &b].map(|model| build(&mut store, model));
        let number = |store: &mut Store, unknown| {
            let model = read(store, unknown);
            build(store, &filled(&model).unwrap())
        };
        let new_a = store.replace_unknowns(at_a, &mut |store, term| number(store, term));
        let new_b = store.replace_unknowns(at_b, &mut |store, term| number(store, term));
        prop_assert_eq!(new_a.map(|term| read(&store, term)), filled(&a));
        if new_a.is_some() && new_a == new_b {
            prop_assert!(store.may_be_equal(at_a, at_b));
        }
    }

    #[test]
    fn equal_terms_have_one_number(a in model(), b in model()) {
        let mut store = Store::new();
        let (at_a, at_b) = (build(&mut store, &a), build(&mut store, &b));
        prop_assert_eq!(at_a == at_b, a == b);
        prop_assert_eq!(build(&mut store, &a), at_a);
        prop_assert_eq!(read(&store, at_a), a.clone());
        prop_assert_eq!(store.has_unknowns(at_a), has_unknowns(&a));
        prop_assert_eq!(store.compare(at_a, at_b) == Ordering::Equal, a == b);
        prop_assert_eq!(store.compare(at_a, at_b), store.compare(at_b, at_a).reverse());
    }

    #[test]
    fn hash_and_order_do_not_depend_on_the_order_of_building(a in model(), b in model()) {
        let (mut one, mut other) = (Store::new(), Store::new());
        let (a1, b1) = (build(&mut one, &a), build(&mut one, &b));
        let (b2, a2) = (build(&mut other, &b), build(&mut other, &a));
        prop_assert_eq!(one.hash(a1), other.hash(a2));
        prop_assert_eq!(one.compare(a1, b1), other.compare(a2, b2));
    }

    #[test]
    fn a_store_shares_the_terms_of_its_base(a in model(), b in model()) {
        let mut base = Store::new();
        let in_base = build(&mut base, &a);
        let base = Arc::new(base);
        let mut store = Store::above(base.clone());
        prop_assert_eq!(build(&mut store, &a), in_base);
        prop_assert_eq!(store.len(), base.len());
        let both = Model::App(7, vec![a, b.clone()]);
        let term = build(&mut store, &both);
        prop_assert_eq!(read(&store, term), both.clone());

        let mut other = Store::above(base);
        other.string("something else, so that the numbers differ");
        let there = build(&mut other, &b);
        let mut copy = [term, in_base];
        other.import(&store, &mut copy);
        prop_assert_eq!(copy[1], in_base);
        prop_assert_eq!(build(&mut other, &both), copy[0]);
        // What was there before isn't added once more.
        prop_assert_eq!(other.parts(copy[0]), [in_base, there]);
    }

    #[test]
    fn collecting_keeps_what_is_needed(a in model(), b in model(), garbage in model()) {
        let mut base = Store::new();
        build(&mut base, &a);
        let mut store = Store::above(Arc::new(base));
        build(&mut store, &garbage);
        let kept = Model::App(7, vec![a.clone(), b.clone()]);
        let mut roots = [build(&mut store, &kept), build(&mut store, &b)];
        let before = store.len();
        let spare = &mut None;
        store.collect(0, &mut roots, spare);
        prop_assert!(store.len() <= before);
        prop_assert_eq!(read(&store, roots[0]), kept.clone());
        prop_assert_eq!(build(&mut store, &kept), roots[0]);
        prop_assert_eq!(build(&mut store, &b), roots[1]);
        // This one uses the tables that the first one has emptied.
        store.collect(0, &mut [], spare);
        prop_assert_eq!(store.bytes_used(), 0);
    }

    #[test]
    fn collecting_leaves_older_terms_alone(old in model(), new in model(), garbage in model()) {
        let mut store = Store::new();
        let at_old = build(&mut store, &old);
        let (kept, bytes) = (store.len(), store.bytes_used());
        build(&mut store, &garbage);
        let both = Model::App(7, vec![old.clone(), new]);
        let mut roots = [build(&mut store, &both), at_old];
        let spare = &mut None;
        store.collect(kept, &mut roots, spare);
        prop_assert_eq!(read(&store, roots[0]), both.clone());
        prop_assert_eq!(build(&mut store, &both), roots[0]);
        // Nobody has asked for this one, but whoever built it still has its number.
        prop_assert_eq!(read(&store, at_old), old.clone());
        prop_assert_eq!(build(&mut store, &old), at_old);
        prop_assert_eq!(roots[1], at_old);
        store.collect(kept, &mut [], spare);
        prop_assert_eq!((store.len(), store.bytes_used()), (kept, bytes));
    }
}

#[test]
fn a_term_lists_what_it_holds() {
    let store = &mut Store::new();
    let [one, two] = [1, 2].map(|value| store.small_int(value));
    let app = store.app(SymbolId(0), &[two, one, two]);
    let list = store.list(SortId(0), &[two, app]);
    let empty = store.empty_set(SortId(0));
    let set = store.insert_item(collection(store, empty), list);
    let empty = store.empty_map(SortId(0));
    let map = store.insert_entry(collection(store, empty), set, one);
    assert_eq!(store.parts(app), [two, one, two]);
    assert_eq!(store.parts(list), [two, app]);
    assert_eq!(store.parts(set), [list]);
    assert_eq!(store.parts(map), [set, one]);
    assert_eq!(store.parts(one), []);
}

#[test]
fn machine_integers_are_cut_to_their_width_and_read_both_ways() {
    let mut store = Store::new();
    let mut check = |width: u32, value: u32, unsigned: u32, signed: i32| {
        let term = store.bits(width, &BigUint::from(value));
        let View::Bits(bits) = store.view(term) else { panic!("not a machine integer") };
        assert_eq!((bits.unsigned(), bits.signed()), (unsigned.into(), signed.into()));
    };
    check(8, 0x1FF, 0xFF, -1);
    check(8, 0x80, 0x80, -128);
    check(8, 0x7F, 0x7F, 127);
    check(1, 1, 1, -1);
    check(0, 1, 0, 0);
}

#[test]
fn an_integer_wraps_around_the_width() {
    let store = &mut Store::new();
    for (width, value, wanted) in
        [(8, -1, 0xFF), (8, 0x100, 0), (8, -0x80, 0x80), (8, -0x181, 0x7F), (100, 5, 5)]
    {
        let wrapped = store.wrap(width, &BigInt::from(value));
        assert_eq!(wrapped, store.bits(width, &BigUint::from(wanted as u32)), "{value}");
    }
    let (all, power) = (store.wrap(100, &BigInt::from(-1)), BigUint::from(1u32) << 100u32);
    assert_eq!(all, store.bits(100, &(power - 1u32)));
}

/// The limit on memory rests on this number.
#[test]
fn big_numbers_count_as_memory_once() {
    let store = &mut Store::new();
    let number = BigInt::from(3).pow(10_000);
    let bytes = number.bits() as usize / 8;
    let before = store.bytes_used();
    store.int(&number);
    let one = store.bytes_used();
    assert!(one >= before + bytes);
    store.int(&number);
    assert_eq!(store.bytes_used(), one);
    store.bits(1 << 20, number.magnitude());
    assert!(store.bytes_used() >= one + bytes);
}
