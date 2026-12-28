//! Machine integers, floats and memory, beside what this processor and a plain model give.

use ferrule_builtins::{Call, Outcome, Problem, find};
use ferrule_term::{SortId, Store, SymbolId, TermId, View};
use num_bigint::{BigInt, BigUint};
use proptest::prelude::*;
use std::collections::HashMap;

const SORT: SortId = SortId(0);
const NAMES: [&str; 2] = ["filled", "memory"];

fn apply(store: &mut Store, hook: &str, args: &[TermId]) -> Outcome {
    let operation = find(hook).unwrap_or_else(|| panic!("there is no {hook}"));
    assert_eq!(operation.args, args.len(), "{hook}");
    let names = &NAMES.map(str::to_owned);
    (operation.run)(&mut Call { store, args, sort: SORT, width: 0, names })
}

fn bits(store: &mut Store, width: u32, value: u64) -> TermId {
    store.bits(width, &BigUint::from(value))
}

/// The value of a machine integer with at most 64 bits.
fn value(store: &Store, term: TermId) -> u64 {
    let View::Bits(bits) = store.view(term) else { panic!("{:?}", store.view(term)) };
    u64::try_from(bits.unsigned()).unwrap()
}

/// Numbers near the places where something changes, and any others.
fn number() -> impl Strategy<Value = u64> {
    let edge = (0u32..64, -2i64..3).prop_map(|(at, by)| (1u64 << at).wrapping_add_signed(by));
    prop_oneof![edge, any::<u64>()]
}

/// What an operation gives for signed numbers `a` and `b` of so many bits.
type Reference = fn(a: i128, b: i128, width: u32) -> Option<i128>;

/// The same number without its sign.
fn plain(value: i128, width: u32) -> i128 {
    value & ((1 << width) - 1)
}

const ARITHMETIC: &[(&str, Reference)] = &[
    ("BITS.add", |a, b, _| Some(a + b)),
    ("BITS.sub", |a, b, _| Some(a - b)),
    ("BITS.mul", |a, b, _| Some(a * b)),
    ("BITS.sdiv", |a, b, _| a.checked_div(b)),
    ("BITS.srem", |a, b, _| a.checked_rem(b)),
    ("BITS.udiv", |a, b, width| plain(a, width).checked_div(plain(b, width))),
    ("BITS.urem", |a, b, width| plain(a, width).checked_rem(plain(b, width))),
    ("BITS.and", |a, b, _| Some(a & b)),
    ("BITS.or", |a, b, _| Some(a | b)),
    ("BITS.xor", |a, b, _| Some(a ^ b)),
    ("BITS.shl", |a, b, width| {
        Some(if plain(b, width) < width.into() { a << plain(b, width) } else { 0 })
    }),
    ("BITS.lshr", |a, b, width| {
        Some(if plain(b, width) < width.into() { plain(a, width) >> plain(b, width) } else { 0 })
    }),
    ("BITS.ashr", |a, b, width| Some(a >> plain(b, width).min(127))),
];

type Comparison = fn(a: i128, b: i128, width: u32) -> bool;

const COMPARISONS: &[(&str, Comparison)] = &[
    ("BITS.eq", |a, b, _| a == b),
    ("BITS.slt", |a, b, _| a < b),
    ("BITS.sle", |a, b, _| a <= b),
    ("BITS.ult", |a, b, width| plain(a, width) < plain(b, width)),
    ("BITS.ule", |a, b, width| plain(a, width) <= plain(b, width)),
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn integers_follow_their_model(a in number(), b in number(), width in 1u32..=64) {
        let store = &mut Store::new();
        let args = [a, b].map(|value| store.wrap(width, &value.into()));
        let [a, b] = [a, b].map(|value| i128::from(value) << (128 - width) >> (128 - width));
        for (hook, reference) in ARITHMETIC {
            let wanted = reference(a, b, width).map(|value| store.wrap(width, &value.into()));
            let found = apply(store, hook, &args);
            prop_assert_eq!(found, wanted.ok_or(Problem::Undefined), "{} {} {} {}", hook, a, b, width);
        }
        for (hook, reference) in COMPARISONS {
            let wanted = TermId::from_bool(reference(a, b, width));
            prop_assert_eq!(apply(store, hook, &args), Ok(wanted), "{} {} {} {}", hook, a, b, width);
        }
        let ones = plain(a, width).count_ones();
        let zeros = plain(a, width).leading_zeros() - (128 - width);
        for (hook, count) in [("BITS.popcount", ones), ("BITS.lzcount", zeros)] {
            let wanted = store.wrap(width, &count.into());
            prop_assert_eq!(apply(store, hook, &args[..1]), Ok(wanted), "{} {} {}", hook, a, width);
        }
    }

    /// Cutting a number in two and putting it together again changes nothing.
    #[test]
    fn pieces_fit_together(a in number(), width in 2u32..=64, at in any::<prop::sample::Index>()) {
        let store = &mut Store::new();
        let whole = store.wrap(width, &a.into());
        let low = 1 + at.index(width as usize - 1) as i64;
        let [zero, at, rest, full] =
            [0, low, i64::from(width) - low, i64::from(width)].map(|n| store.small_int(n));
        let lower = apply(store, "BITS.slice", &[whole, zero, at]).unwrap();
        let upper = apply(store, "BITS.slice", &[whole, at, rest]).unwrap();
        prop_assert_eq!(apply(store, "BITS.concat", &[upper, lower]), Ok(whole));
        prop_assert_eq!(apply(store, "BITS.truncate", &[whole, at]), Ok(lower));
        let extended = apply(store, "BITS.zext", &[lower, full]).unwrap();
        prop_assert_eq!(value(store, extended), value(store, lower));
        prop_assert_eq!(apply(store, "BITS.slice", &[whole, at, full]), Err(Problem::Undefined));
    }

    /// A byte is what was written there last, or what was there at the start.
    #[test]
    fn memory_follows_its_model(
        writes in prop::collection::vec((0u64..24, 0usize..5, any::<u64>(), any::<bool>()), 0..12),
        reads in prop::collection::vec((0u64..24, 0usize..5, any::<bool>()), 8),
    ) {
        const FIRST: u64 = u64::MAX - 11; // So the addresses go past the last one.
        let store = &mut Store::new();
        let map = store.empty_map(SORT);
        let byte = bits(store, 8, 0xcc);
        let filled = store.app(SymbolId(0), &[byte]);
        let mut memory = store.app(SymbolId(1), &[filled, map]);
        let mut model: HashMap<u64, u8> = HashMap::new();
        let place = |at: u64, index: usize| FIRST.wrapping_add(at).wrapping_add(index as u64);
        for (at, size, number, is_big) in writes {
            let mut bytes = number.to_le_bytes()[..1 << size.min(3)].to_vec();
            let number = store.wrap(8 * bytes.len() as u32, &number.into());
            let address = bits(store, 64, place(at, 0));
            let args = [memory, address, number, TermId::from_bool(is_big)];
            memory = apply(store, "MEMORY.store", &args).unwrap();
            if is_big {
                bytes.reverse();
            }
            model.extend(bytes.iter().enumerate().map(|(index, &byte)| (place(at, index), byte)));
        }
        for (at, size, is_big) in reads {
            let bytes = 1 << size.min(3);
            let width = store.small_int(8 * bytes as i64);
            let address = bits(store, 64, place(at, 0));
            let args = [memory, address, width, TermId::from_bool(is_big)];
            let found = apply(store, "MEMORY.load", &args).unwrap();
            let mut wanted: Vec<u8> =
                (0..bytes).map(|index| *model.get(&place(at, index)).unwrap_or(&0xcc)).collect();
            if !is_big {
                wanted.reverse();
            }
            let wanted = wanted.iter().fold(0, |value, &byte| value << 8 | u64::from(byte));
            prop_assert_eq!(value(store, found), wanted);
        }
    }
}

/// Bits of floats: every kind of number, and those near the places where something changes.
fn float() -> impl Strategy<Value = f64> {
    prop_oneof![
        any::<u64>().prop_map(f64::from_bits),
        any::<f32>().prop_map(f64::from),
        (-70i32..70, -3i32..4).prop_map(|(at, by)| 2f64.powi(at) + f64::from(by)),
        (-9i32..9).prop_map(|halves| f64::from(halves) / 2.0),
        prop::sample::select(vec![0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN, 5e-324]),
    ]
}

/// The bits of a result, with the same ones for everything that isn't a number.
fn bits64(value: f64) -> u64 {
    if value.is_nan() { 0x7ff8 << 48 } else { value.to_bits() }
}

fn bits32(value: f32) -> u64 {
    if value.is_nan() { 0x7fc0_0000 } else { value.to_bits().into() }
}

type Function<F> = (&'static str, usize, fn(F, F) -> F);

/// The operations, with this processor's answer in one of the formats.
macro_rules! functions {
    ($name:ident, $float:ty) => {
        const $name: &[Function<$float>] = &[
            ("BITS.fadd", 2, |a, b| a + b),
            ("BITS.fsub", 2, |a, b| a - b),
            ("BITS.fmul", 2, |a, b| a * b),
            ("BITS.fdiv", 2, |a, b| a / b),
            ("BITS.fsqrt", 1, |a, _| a.sqrt()),
            ("BITS.fceil", 1, |a, _| a.ceil()),
            ("BITS.ffloor", 1, |a, _| a.floor()),
            ("BITS.ftrunc", 1, |a, _| a.trunc()),
            ("BITS.fround", 1, |a, _| a.round_ties_even()),
        ];
    };
}
functions!(DOUBLE, f64);
functions!(SINGLE, f32);

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    #[test]
    fn floats_follow_this_processor(a in float(), b in float()) {
        let store = &mut Store::new();
        let args = [a, b].map(|value| bits(store, 64, value.to_bits()));
        for (hook, count, run) in DOUBLE {
            let found = apply(store, hook, &args[..*count]).unwrap();
            prop_assert_eq!(value(store, found), bits64(run(a, b)), "{} {} {}", hook, a, b);
        }
        for (hook, wanted) in [("BITS.feq", a == b), ("BITS.flt", a < b), ("BITS.fle", a <= b)] {
            prop_assert_eq!(apply(store, hook, &args), Ok(TermId::from_bool(wanted)));
        }
        prop_assert_eq!(apply(store, "BITS.fnan", &args[..1]), Ok(TermId::from_bool(a.is_nan())));
        prop_assert_eq!(
            apply(store, "BITS.ffinite", &args[..1]),
            Ok(TermId::from_bool(a.is_finite()))
        );
        for (hook, wanted) in [("BITS.fneg", -a), ("BITS.fabs", a.abs())] {
            let found = apply(store, hook, &args[..1]).unwrap();
            prop_assert_eq!(value(store, found), wanted.to_bits());
        }
        let small = store.small_int(32);
        let found = apply(store, "BITS.float2float", &[args[0], small]).unwrap();
        #[allow(clippy::cast_possible_truncation)]
        let (x, y) = (a as f32, b as f32);
        prop_assert_eq!(value(store, found), bits32(x), "{} to 32 bits", a);
        let args = [x, y].map(|value| bits(store, 32, value.to_bits().into()));
        for (hook, count, run) in SINGLE {
            let found = apply(store, hook, &args[..*count]).unwrap();
            prop_assert_eq!(value(store, found), bits32(run(x, y)), "{} {} {}", hook, x, y);
        }
    }

    #[test]
    fn floats_and_integers_become_each_other(a in float(), number in number()) {
        let store = &mut Store::new();
        let argument = bits(store, 64, a.to_bits());
        let found = apply(store, "BITS.float2int", &[argument]);
        if a.is_finite() {
            let View::Int(found) = store.view(found.unwrap()) else { panic!("{a}") };
            let found = found.to_big().into_owned();
            // A float this large is an integer, and its digits are exact.
            let wanted: BigInt = format!("{:.0}", a.trunc()).parse().unwrap();
            prop_assert_eq!(found, wanted, "{}", a);
        } else {
            prop_assert_eq!(found, Err(Problem::Undefined));
        }
        for (width, signed, unsigned) in [
            (32, bits32(number.cast_signed() as f32), bits32(number as f32)),
            (64, bits64(number.cast_signed() as f64), bits64(number as f64)),
        ] {
            let width = store.small_int(width);
            for (number, wanted) in
                [(BigInt::from(number.cast_signed()), signed), (number.into(), unsigned)]
            {
                let number = store.int(&number);
                let found = apply(store, "BITS.int2float", &[number, width]).unwrap();
                prop_assert_eq!(value(store, found), wanted);
            }
        }
    }
}

/// Changes the format of a float.
fn convert(store: &mut Store, float: TermId, width: i64) -> TermId {
    let width = store.small_int(width);
    apply(store, "BITS.float2float", &[float, width]).unwrap()
}

/// Nothing here can compute with 16 bits. But in 64 bits these are exact, or exact enough to be
/// rounded a second time.
#[test]
fn half_precision_follows_double_precision() {
    let store = &mut Store::new();
    for a in 0..1 << 16 {
        // All pairs would take too long, so each number meets another one.
        let args = [a, a * 40_503 % (1 << 16)];
        let halves = args.map(|value| bits(store, 16, value));
        let doubles = halves.map(|half| convert(store, half, 64));
        for (hook, count, _) in &DOUBLE[..5] {
            let wanted = apply(store, hook, &doubles[..*count]).unwrap();
            let wanted = convert(store, wanted, 16);
            assert_eq!(apply(store, hook, &halves[..*count]), Ok(wanted), "{hook} {args:x?}");
        }
    }
}

/// A square root in the two large formats: that of a square is exact.
#[test]
fn large_formats_have_exact_roots() {
    let store = &mut Store::new();
    let mut float = |number: u128, width: i64| {
        let args = [store.int(&number.into()), store.small_int(width)];
        apply(store, "BITS.int2float", &args).unwrap()
    };
    let numbers = [1, 2, 3, 1 << 31, (1 << 32) - 1, 0x1234_5679];
    let pairs = numbers.map(|n| [80, 128].map(|width| (float(n, width), float(n * n, width))));
    for (root, square) in pairs.into_iter().flatten() {
        assert_eq!(apply(store, "BITS.fsqrt", &[square]), Ok(root));
        assert_eq!(apply(store, "BITS.fmul", &[root, root]), Ok(square));
    }
}

/// Reads a word of `floats.txt`.
fn read(store: &mut Store, word: &str) -> TermId {
    if let Some((width, digits)) = word.split_once(':') {
        let digits = BigUint::parse_bytes(digits.as_bytes(), 16).unwrap();
        return store.bits(width.parse().unwrap(), &digits);
    }
    match word {
        "true" | "false" => TermId::from_bool(word == "true"),
        _ => store.int(&word.parse().unwrap()),
    }
}

#[test]
fn other_formats_follow_mpfr() {
    let store = &mut Store::new();
    for line in include_str!("floats.txt").lines().filter(|line| !line.starts_with('#')) {
        let (question, wanted) = line.split_once(" = ").unwrap();
        let mut words = question.split(' ');
        let hook = format!("BITS.{}", words.next().unwrap());
        let args: Vec<TermId> = words.map(|word| read(store, word)).collect();
        let found = apply(store, &hook, &args);
        match wanted {
            "undefined" => assert_eq!(found, Err(Problem::Undefined), "{line}"),
            _ => assert_eq!(found, Ok(read(store, wanted)), "{line}"),
        }
    }
}

#[test]
fn different_widths_do_not_mix() {
    let store = &mut Store::new();
    let (short, long) = (bits(store, 8, 1), bits(store, 16, 1));
    for hook in ["BITS.add", "BITS.eq", "BITS.fadd", "BITS.udiv"] {
        assert_eq!(apply(store, hook, &[short, long]), Err(Problem::Undefined), "{hook}");
    }
    // Only the distance of a shift can have another width.
    assert_eq!(apply(store, "BITS.shl", &[short, long]), Ok(bits(store, 8, 2)));
    let (narrow, wide) = (store.small_int(4), store.small_int(12));
    assert_eq!(apply(store, "BITS.zext", &[short, narrow]), Err(Problem::Undefined));
    assert_eq!(apply(store, "BITS.truncate", &[short, wide]), Err(Problem::Undefined));
}
