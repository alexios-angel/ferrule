//! What the operations give where the real K can't tell. K's compiled code counts the bytes of a text
//! instead of its characters, has some operations on machine integers for a few widths only, and
//! never sees an unknown.

use ferrule_builtins::{Call, Outcome, Problem, find};
use ferrule_term::{SortId, Store, TermId};
use num_bigint::BigInt;
use proptest::prelude::*;

/// Operations don't look at the sorts of their arguments, so one sort is enough here.
const SORT: SortId = SortId(0);

/// Applies an operation. If it gives a machine integer, that has `width` bits.
fn apply_wide(store: &mut Store, width: u32, hook: &str, args: &[TermId]) -> Outcome {
    let operation = find(hook).unwrap_or_else(|| panic!("there is no {hook}"));
    (operation.run)(&mut Call { store, args, sort: SORT, width, names: &[] })
}

fn apply(store: &mut Store, hook: &str, args: &[TermId]) -> Outcome {
    apply_wide(store, 0, hook, args)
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

#[test]
fn a_division_by_zero_is_undefined() {
    let store = &mut Store::new();
    let args = [store.small_int(7), store.small_int(0)];
    for hook in ["INT.tdiv", "INT.tmod", "INT.ediv", "INT.emod"] {
        assert_eq!(apply(store, hook, &args), Err(Problem::Undefined), "{hook}");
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
fn every_operation_has_its_own_name() {
    let mut names: Vec<&str> = ferrule_builtins::all().map(|builtin| builtin.hook).collect();
    names.sort_unstable();
    assert!(names.is_sorted_by(|a, b| a < b), "a name is in two tables");
}
