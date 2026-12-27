//! What the operations give where the real K can't tell. K's compiled code counts the bytes of a text
//! instead of its characters, has some operations on machine integers for a few widths only, and
//! never sees an unknown.

use ferrule_builtins::{Call, Outcome, Problem, find};
use ferrule_term::{SortId, Store, SymbolId, TermId, View};
use num_bigint::{BigInt, BigUint};
use proptest::prelude::*;

/// Operations don't look at the sorts of their arguments, so one sort is enough here.
const SORT: SortId = SortId(0);

/// The symbols that tell an operation how to read bytes. Each stands at the place of its number.
const NAMES: [&str; 5] =
    ["littleEndianBytes", "bigEndianBytes", "signedBytes", "unsignedBytes", "memory"];
const LITTLE: SymbolId = SymbolId(0);
const BIG: SymbolId = SymbolId(1);
const SIGNED: SymbolId = SymbolId(2);
const UNSIGNED: SymbolId = SymbolId(3);
const MEMORY: SymbolId = SymbolId(4);

/// Applies an operation. If it gives a machine integer, that has `width` bits.
fn apply_wide(store: &mut Store, width: u32, hook: &str, args: &[TermId]) -> Outcome {
    let operation = find(hook).unwrap_or_else(|| panic!("there is no {hook}"));
    let names = &NAMES.map(str::to_owned);
    (operation.run)(&mut Call { store, args, sort: SORT, width, names })
}

fn apply(store: &mut Store, hook: &str, args: &[TermId]) -> Outcome {
    apply_wide(store, 0, hook, args)
}

fn bits(store: &mut Store, width: u32, value: u32) -> TermId {
    store.bits(width, &BigUint::from(value))
}

/// Applies an operation on text to texts and places.
fn on_text(store: &mut Store, hook: &str, texts: &[&str], places: &[i64]) -> Outcome {
    let mut args: Vec<TermId> = texts.iter().map(|text| store.string(text)).collect();
    args.extend(places.iter().map(|&place| store.small_int(place)));
    apply(store, hook, &args)
}

/// Integers of 64 bits are computed by themselves, and all others as big numbers. The interesting
/// ones are near the border between the two.
fn integer() -> impl Strategy<Value = i128> {
    let border = 1i128 << 63;
    prop_oneof![
        -9i128..9,
        any::<i64>().prop_map(i128::from),
        (-3i128..3, prop::sample::select(vec![-border, border])).prop_map(|(a, b)| a + b),
        any::<i64>().prop_map(|value| i128::from(value) << 30),
    ]
}

/// What an operation gives in ordinary arithmetic. Nothing means that the reference can't tell.
type Reference = fn(i128, i128) -> Option<i128>;
type Comparison = fn(&i128, &i128) -> bool;

const ARITHMETIC: &[(&str, Reference)] = &[
    ("INT.add", i128::checked_add),
    ("INT.sub", i128::checked_sub),
    ("INT.mul", i128::checked_mul),
    ("INT.tdiv", i128::checked_div),
    ("INT.tmod", i128::checked_rem),
    ("INT.ediv", i128::checked_div_euclid),
    ("INT.emod", i128::checked_rem_euclid),
    ("INT.and", |a, b| Some(a & b)),
    ("INT.or", |a, b| Some(a | b)),
    ("INT.xor", |a, b| Some(a ^ b)),
    ("INT.min", |a, b| Some(a.min(b))),
    ("INT.max", |a, b| Some(a.max(b))),
    ("INT.shr", |a, b| Some(a >> u32::try_from(b).ok()?.min(127))),
];

const COMPARISONS: &[(&str, Comparison)] = &[
    ("INT.eq", i128::eq),
    ("INT.ne", i128::ne),
    ("INT.lt", i128::lt),
    ("INT.le", i128::le),
    ("INT.gt", i128::gt),
    ("INT.ge", i128::ge),
];

proptest! {
    #[test]
    fn integers_follow_ordinary_arithmetic(a in integer(), b in integer()) {
        let store = &mut Store::new();
        let args = [store.int(&BigInt::from(a)), store.int(&BigInt::from(b))];
        for (hook, reference) in ARITHMETIC {
            if let Some(value) = reference(a, b) {
                let wanted = store.int(&BigInt::from(value));
                prop_assert_eq!(apply(store, hook, &args), Ok(wanted), "{} {} {}", hook, a, b);
            }
        }
        for (hook, reference) in COMPARISONS {
            let wanted = TermId::from_bool(reference(&a, &b));
            prop_assert_eq!(apply(store, hook, &args), Ok(wanted), "{} {} {}", hook, a, b);
        }
    }
}

/// Any kind of term, with the edges of each kind.
fn anything(store: &mut Store, choice: u8) -> TermId {
    let numbers = [0, 1, -1, 7, 64, i64::MAX, i64::MIN];
    let (kind, which) = (choice % 11, choice / 11);
    let number = numbers[usize::from(which) % numbers.len()];
    match kind {
        0 => store.small_int(number),
        1 => store.int(&(BigInt::from(number) << 70)),
        2 => bits(store, 8 << (which % 4), number as u32),
        3 => TermId::from_bool(which % 2 == 0),
        4 => store.string(["", "a", "-12", "\u{e9}\u{4e2d}x"][usize::from(which) % 4]),
        5 => store.bytes(&[1, 2, 255][..usize::from(which) % 4]),
        6 => store.unknown(SORT, "X", 0),
        7 => {
            let items = [store.small_int(number), store.unknown(SORT, "Y", 0)];
            store.list(SORT, &items[..usize::from(which) % 3])
        }
        8 => store.empty_set(SORT),
        9 => store.empty_map(SORT),
        _ => store.app(SymbolId(u32::from(which) % 4), &[]),
    }
}

proptest! {
    /// Nothing has checked the sorts of the arguments, so an operation has to expect anything.
    #[test]
    fn no_argument_crashes_an_operation(
        choices in prop::array::uniform4(0u8..77),
        width in prop::sample::select(vec![0, 1, 8, 64, 65]),
    ) {
        for operation in ferrule_builtins::all() {
            let store = &mut Store::new();
            let args = choices.map(|choice| anything(store, choice));
            let _ = apply_wide(store, width, operation.hook, &args[..operation.args]);
        }
    }
}

#[test]
fn a_division_by_zero_is_undefined() {
    let store = &mut Store::new();
    let args = [store.small_int(7), store.small_int(0)];
    for hook in ["INT.tdiv", "INT.tmod", "INT.ediv", "INT.emod"] {
        assert_eq!(apply(store, hook, &args), Err(Problem::Undefined), "{hook}");
    }
}

/// The quotient of the smallest number and -1 is one too large, whatever the width.
#[test]
fn a_signed_quotient_that_does_not_fit_is_undefined() {
    let store = &mut Store::new();
    for width in [1u32, 8, 64, 256] {
        let smallest = -(BigInt::from(1) << (width - 1));
        let [least, next, minus_one] = [smallest.clone(), smallest + 1, BigInt::from(-1)]
            .map(|value| store.wrap(width, &value));
        for hook in ["MINT.sdiv", "MINT.srem"] {
            let divided = apply_wide(store, width, hook, &[least, minus_one]);
            assert_eq!(divided, Err(Problem::Undefined), "{hook} {width}");
            assert!(apply_wide(store, width, hook, &[next, minus_one]).is_ok(), "{hook} {width}");
        }
    }
}

/// If one side of "and" is false, nobody needs to know the other one.
#[test]
fn one_side_can_decide() {
    let store = &mut Store::new();
    let (no, yes, unknown) = (TermId::FALSE, TermId::TRUE, store.unknown(SORT, "X", 0));
    for (hook, enough, open) in [("BOOL.and", no, yes), ("BOOL.or", yes, no)] {
        for args in [[enough, unknown], [unknown, enough]] {
            assert_eq!(apply(store, hook, &args), Ok(enough), "{hook}");
        }
        for args in [[open, unknown], [unknown, open], [unknown, unknown]] {
            assert_eq!(apply(store, hook, &args), Err(Problem::Unknown), "{hook}");
        }
    }
}

#[test]
fn a_place_in_a_text_counts_characters() {
    let store = &mut Store::new();
    let text = "é日本x日";
    for (hook, texts, places, wanted) in [
        ("STRING.length", &[text][..], &[][..], Some(5)),
        ("STRING.find", &[text, "日"], &[0], Some(1)),
        ("STRING.find", &[text, "日"], &[2], Some(4)),
        ("STRING.find", &[text, "日"], &[5], Some(-1)),
        ("STRING.find", &[text, ""], &[4], Some(4)),
        ("STRING.find", &[text, ""], &[5], Some(-1)),
        ("STRING.rfind", &[text, "日"], &[5], Some(4)),
        ("STRING.rfind", &[text, "日"], &[3], Some(1)),
        ("STRING.rfind", &[text, "日"], &[0], Some(-1)),
        ("STRING.findChar", &[text, "x本"], &[0], Some(2)),
        ("STRING.rfindChar", &[text, "é日"], &[3], Some(1)),
        ("STRING.countAllOccurrences", &[text, "日"], &[], Some(2)),
        ("STRING.countAllOccurrences", &[text, ""], &[], Some(5)),
        ("STRING.ord", &["日"], &[], Some(0x65e5)),
        ("STRING.ord", &["é日"], &[], None),
        ("STRING.ord", &[""], &[], None),
    ] {
        let wanted = wanted.map(|value| store.small_int(value)).ok_or(Problem::Undefined);
        assert_eq!(on_text(store, hook, texts, places), wanted, "{hook} {texts:?} {places:?}");
    }
    for (hook, texts, places, wanted) in [
        ("STRING.substr", &[text][..], &[1, 3][..], Some("日本")),
        ("STRING.substr", &[text], &[4, 5], Some("日")),
        ("STRING.substr", &[text], &[3, 6], None),
        ("STRING.substr", &[text], &[2, 1], None),
        ("STRING.replace", &[text, "日", "é"], &[1], Some("éé本x日")),
        ("STRING.replaceAll", &[text, "", "-"], &[], Some("-é-日-本-x-日")),
        ("STRING.chr", &[], &[0x65e5], Some("日")),
        ("STRING.chr", &[], &[0xd800], None),
        ("STRING.chr", &[], &[-1], None),
    ] {
        let wanted = wanted.map(|text| store.string(text)).ok_or(Problem::Undefined);
        assert_eq!(on_text(store, hook, texts, places), wanted, "{hook} {texts:?} {places:?}");
    }
}

#[test]
fn bytes_are_read_in_either_order_with_or_without_a_sign() {
    let store = &mut Store::new();
    for (bytes, order, sign, value) in [
        (&[1, 2][..], LITTLE, UNSIGNED, 0x0201),
        (&[1, 2], BIG, UNSIGNED, 0x0102),
        (&[0xfe, 0xff], LITTLE, SIGNED, -2),
        (&[0xff, 0xfe], BIG, SIGNED, -2),
        (&[0xff, 0xfe], BIG, UNSIGNED, 0xfffe),
        (&[0x80, 0], LITTLE, SIGNED, 0x80),
        (&[], BIG, SIGNED, 0),
    ] {
        let (order, sign) = (store.app(order, &[]), store.app(sign, &[]));
        let (length, value) = (store.small_int(bytes.len() as i64), store.small_int(value));
        let bytes = store.bytes(bytes);
        assert_eq!(apply(store, "BYTES.bytes2int", &[bytes, order, sign]), Ok(value));
        assert_eq!(apply(store, "BYTES.int2bytes", &[length, value, order]), Ok(bytes));
    }
    // Only the lowest bytes fit, and a larger place is filled with the sign.
    for (length, value, bytes) in
        [(1, 0x0201, &[1][..]), (2, i64::from(i32::MIN), &[0, 0]), (3, -2, &[0xfe, 0xff, 0xff])]
    {
        let args = [store.small_int(length), store.small_int(value), store.app(LITTLE, &[])];
        assert_eq!(apply(store, "BYTES.int2bytes", &args), Ok(store.bytes(bytes)));
    }
}

#[test]
fn nothing_outside_of_the_bytes_is_touched() {
    let store = &mut Store::new();
    let numbers = [0, 1, 2, 3, 4, 5].map(|value| store.small_int(value));
    let int = |value: usize| numbers[value];
    let (bytes, more) = (store.bytes(&[7, 8, 9]), store.bytes(&[1, 2]));
    for (hook, args, wanted) in [
        ("BYTES.get", &[bytes, int(3)][..], None),
        ("BYTES.update", &[bytes, int(2), int(5)], Some(&[7, 8, 5][..])),
        ("BYTES.update", &[bytes, int(3), int(5)], None),
        ("BYTES.substr", &[bytes, int(1), int(3)], Some(&[8, 9])),
        ("BYTES.substr", &[bytes, int(1), int(4)], None),
        ("BYTES.substr", &[bytes, int(2), int(1)], None),
        ("BYTES.replaceAt", &[bytes, int(1), more], Some(&[7, 1, 2])),
        ("BYTES.replaceAt", &[bytes, int(2), more], None),
        ("BYTES.memset", &[bytes, int(1), int(2), int(5)], Some(&[7, 5, 5])),
        ("BYTES.memset", &[bytes, int(2), int(2), int(5)], None),
        ("BYTES.padLeft", &[bytes, int(5), int(0)], Some(&[0, 0, 7, 8, 9])),
        ("BYTES.padRight", &[bytes, int(4), int(1)], Some(&[7, 8, 9, 1])),
        ("BYTES.padRight", &[bytes, int(2), int(1)], Some(&[7, 8, 9])),
    ] {
        let wanted = wanted.map(|bytes| store.bytes(bytes)).ok_or(Problem::Undefined);
        assert_eq!(apply(store, hook, args), wanted, "{hook} {args:?}");
    }
}

#[test]
fn a_machine_integer_of_any_width_becomes_bytes_and_back() {
    let store = &mut Store::new();
    for (width, value, bytes) in [
        (8, 0xfe, &[0xfe][..]),
        (12, 0xabc, &[0x0a, 0xbc]),
        (16, 0x0102, &[1, 2]),
        (32, 1, &[0, 0, 0, 1]),
    ] {
        let (number, bytes) = (bits(store, width, value), store.bytes(bytes));
        assert_eq!(apply(store, "MINT.MInt2bytes", &[number]), Ok(bytes));
        assert_eq!(apply_wide(store, width, "MINT.bytes2MInt", &[bytes]), Ok(number));
        let wanted = store.small_int(width.into());
        assert_eq!(apply(store, "MINT.bitwidth", &[number]), Ok(wanted));
    }
    // Only the last bytes fit.
    let (long, last) = (store.bytes(&[1, 2, 3]), bits(store, 16, 0x0203));
    assert_eq!(apply_wide(store, 16, "MINT.bytes2MInt", &[long]), Ok(last));
}

/// K has these two operations, but its compiled code can't compute either of them.
#[test]
fn a_machine_integer_changes_its_width_with_or_without_its_sign() {
    let store = &mut Store::new();
    for (from, to) in (1..=7).flat_map(|from| (1..=7).map(move |to| (from, to))) {
        for value in 0..1u32 << from {
            let is_negative = value >> (from - 1) == 1;
            let above = if is_negative { u32::MAX << from } else { 0 };
            let kept = (1 << to) - 1;
            let number = bits(store, from, value);
            let (plain, signed) =
                (bits(store, to, value & kept), bits(store, to, (value | above) & kept));
            assert_eq!(apply_wide(store, to, "MINT.round", &[number]), Ok(plain));
            assert_eq!(apply_wide(store, to, "MINT.sext", &[number]), Ok(signed));
        }
    }
}

#[test]
fn a_place_can_be_a_machine_integer_of_any_width() {
    let store = &mut Store::new();
    let items = [5, 6, 7].map(|value| store.small_int(value));
    let (list, bytes) = (store.list(SORT, &items), store.bytes(&[5, 6, 7]));
    // The last place is 255 without a sign and -1 with one, and a place has none.
    let (one, three, last) = (bits(store, 8, 1), bits(store, 8, 3), bits(store, 8, 255));
    let six = bits(store, 8, 6);
    assert_eq!(apply(store, "LIST.getMInt", &[list, one]), Ok(items[1]));
    assert_eq!(apply(store, "LIST.getMInt", &[list, last]), Err(Problem::Undefined));
    assert_eq!(apply_wide(store, 8, "LIST.sizeMInt", &[list]), Ok(three));
    let changed = store.list(SORT, &[items[0], items[0], items[2]]);
    assert_eq!(apply(store, "LIST.updateMInt", &[list, one, items[0]]), Ok(changed));
    assert_eq!(apply_wide(store, 8, "BYTES.getMInt", &[bytes, one]), Ok(six));
    assert_eq!(apply_wide(store, 8, "BYTES.getMInt", &[bytes, three]), Err(Problem::Undefined));
    assert_eq!(apply_wide(store, 8, "BYTES.lengthMInt", &[bytes]), Ok(three));
}

/// Such a result is defined, although nobody can hold it. That must never look as if there was none.
#[test]
fn a_huge_result_is_not_an_undefined_one() {
    let store = &mut Store::new();
    let (three, order) = (store.small_int(3), store.app(LITTLE, &[]));
    let (list, bytes) = (store.list(SORT, &[three]), store.bytes(&[1]));
    for power in [28, 40, 70] {
        let huge = store.int(&(BigInt::from(1) << power));
        for (hook, args) in [
            ("INT.shl", &[three, huge][..]),
            ("INT.pow", &[three, huge]),
            ("LIST.make", &[huge, three]),
            ("BYTES.padLeft", &[bytes, huge, three]),
            ("BYTES.padRight", &[bytes, huge, three]),
            ("BYTES.int2bytes", &[huge, three, order]),
        ] {
            assert_eq!(apply(store, hook, args), Err(Problem::TooLarge), "{hook} {power}");
        }
        // Here the length is that of something that has to be there already.
        for (hook, args) in [
            ("LIST.fill", &[list, three, huge, three][..]),
            ("BYTES.memset", &[bytes, three, huge, three]),
        ] {
            assert_eq!(apply(store, hook, args), Err(Problem::Undefined), "{hook} {power}");
        }
    }
}

/// Nobody can interrupt an operation, so one that would take minutes isn't started.
#[test]
fn an_operation_that_takes_too_long_is_refused() {
    let store = &mut Store::new();
    let [long, half, three] = [1 << 26, 1 << 25, 1].map(|bits: u32| (BigInt::from(1) << bits) + 1);
    let [long, half, three] = [long, half, three].map(|value| store.int(&value));
    for (hook, args) in [
        ("INT.mul", &[long, long][..]),
        ("INT.tdiv", &[long, half]),
        ("INT.tmod", &[long, half]),
        ("INT.ediv", &[long, half]),
        ("INT.emod", &[long, half]),
        ("INT.powmod", &[three, half, half]),
    ] {
        assert_eq!(apply(store, hook, args), Err(Problem::TooLarge), "{hook}");
    }
    // One of the two may be long.
    for (hook, args) in [
        ("INT.mul", &[long, three][..]),
        ("INT.tdiv", &[long, three]),
        ("INT.tmod", &[three, long]),
    ] {
        assert!(apply(store, hook, args).is_ok(), "{hook}");
    }
}

/// Two unknown items may turn out to be the same, and the order depends on what they are.
#[test]
fn unknown_keys_leave_the_order_and_the_number_open() {
    let store = &mut Store::new();
    let (three, unknown) = (store.small_int(3), store.unknown(SORT, "X", 0));
    let (one, two) = (store.list(SORT, &[unknown]), store.list(SORT, &[three, unknown]));
    let (one, two) = (
        apply(store, "SET.list2set", &[one]).unwrap(),
        apply(store, "SET.list2set", &[two]).unwrap(),
    );
    for hook in ["SET.size", "SET.choice", "SET.set2list"] {
        assert_eq!(apply(store, hook, &[two]), Err(Problem::Unknown), "{hook}");
    }
    assert_eq!(apply(store, "SET.size", &[one]), Ok(store.small_int(1)));
    assert_eq!(apply(store, "SET.choice", &[one]), Ok(unknown));

    let empty = store.empty_map(SORT);
    let mut map = |keys: &[TermId]| {
        keys.iter().fold(empty, |map, &key| {
            let View::Map(entries) = store.view(map) else { unreachable!() };
            store.insert_entry(entries, key, three)
        })
    };
    let (one, two) = (map(&[unknown]), map(&[three, unknown]));
    for hook in ["MAP.choice", "MAP.keys_list", "MAP.values"] {
        assert_eq!(apply(store, hook, &[two]), Err(Problem::Unknown), "{hook}");
        assert!(apply(store, hook, &[one]).is_ok(), "{hook}");
        assert_eq!(apply(store, hook, &[empty]).is_ok(), hook != "MAP.choice", "{hook}");
    }
}

#[test]
fn a_set_becomes_a_list_and_back() {
    let store = &mut Store::new();
    let items = [3, 1, 3, 2].map(|value| store.small_int(value));
    let list = store.list(SORT, &items);
    let set = apply(store, "SET.list2set", &[list]).unwrap();
    assert_eq!(apply(store, "SET.size", &[set]), Ok(items[0]));
    let sorted = apply(store, "SET.set2list", &[set]).unwrap();
    assert_eq!(apply(store, "SET.list2set", &[sorted]), Ok(set));
    let chosen = apply(store, "SET.choice", &[set]).unwrap();
    assert_eq!(apply(store, "SET.in", &[chosen, set]), Ok(TermId::TRUE));
    let empty = store.empty_set(SORT);
    assert_eq!(apply(store, "SET.choice", &[empty]), Err(Problem::Undefined));
}

#[test]
fn a_choice_takes_one_of_two_values() {
    let store = &mut Store::new();
    let (a, b, wide) = (bits(store, 8, 1), bits(store, 8, 2), bits(store, 9, 2));
    assert_eq!(apply(store, "BITS.pick", &[TermId::TRUE, a, b]), Ok(a));
    assert_eq!(apply(store, "BITS.pick", &[TermId::FALSE, a, b]), Ok(b));
    assert_eq!(apply(store, "BITS.pick", &[TermId::TRUE, a, wide]), Err(Problem::Undefined));
    let unknown = store.unknown(SORT, "x", 0);
    assert_eq!(apply(store, "BITS.pick", &[unknown, a, b]), Err(Problem::Unknown));
}

#[test]
fn the_parts_of_a_term_come_in_order() {
    let store = &mut Store::new();
    let (a, b) = (store.token(SORT, "a"), store.token(SORT, "b"));
    let inside = store.app(LITTLE, &[b, a]);
    let twice = store.list(SORT, &[inside, a, inside]);
    let term = store.app(BIG, &[twice]);
    let wanted: [(&str, &[TermId]); 3] =
        [("", &[b, a]), ("littleEndianBytes", &[inside]), ("signedBytes", &[])];
    for (name, parts) in wanted {
        let (name, parts) = (store.string(name), store.list(SORT, parts));
        assert_eq!(apply(store, "TERM.parts", &[term, name]), Ok(parts));
    }
}

/// A map with one entry.
fn single(store: &mut Store, key: TermId, value: TermId) -> TermId {
    let empty = store.empty_map(SORT);
    let View::Map(empty) = store.view(empty) else { unreachable!("it is a map") };
    store.insert_entry(empty, key, value)
}

#[test]
fn parts_of_a_term_are_exchanged_once() {
    let store = &mut Store::new();
    let (a, b) = (store.token(SORT, "a"), store.token(SORT, "b"));
    let larger = store.app(LITTLE, &[a]);
    let map = single(store, a, larger);
    let before = store.list(SORT, &[a, b, a]);
    let before = store.app(BIG, &[before]);
    // The new part has an `a` too, which stays.
    let after = store.list(SORT, &[larger, b, larger]);
    let after = store.app(BIG, &[after]);
    assert_eq!(apply(store, "TERM.exchange", &[before, map]), Ok(after));
    // Two keys of a map could become the same.
    assert_eq!(apply(store, "TERM.exchange", &[map, map]), Err(Problem::Unknown));
}

#[test]
fn a_call_leaves_the_memory_that_it_gives() {
    let store = &mut Store::new();
    let (address, byte) = (bits(store, 64, 5), bits(store, 8, 7));
    let written = single(store, address, byte);
    let start = store.unknown(SORT, "m", 0);
    let after = store.app(MEMORY, &[start, written]);
    let nothing = store.list(SORT, &[]);
    assert_eq!(apply(store, "MEMORY.exchange", &[start, after, nothing]), Ok(after));
    assert_eq!(apply(store, "MEMORY.exchange", &[after, start, nothing]), Err(Problem::Unknown));
}

#[test]
fn every_operation_has_its_own_name() {
    let mut names: Vec<&str> = ferrule_builtins::all().map(|builtin| builtin.hook).collect();
    names.sort_unstable();
    assert!(names.is_sorted_by(|a, b| a < b), "a name is in two tables");
}
