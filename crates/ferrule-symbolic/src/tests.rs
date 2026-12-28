//! Every simplification gives the same number as the operation itself, for every small input.

use crate::hooks::tables::ALWAYS_DEFINED;
use crate::hooks::{Context, Rules};
use crate::op::{Op, compute, ones};
use crate::question::{Possible, Question};
use crate::value::{Input, ValueId, Values};
use ferrule_builtins::{Call, Problem};
use ferrule_term::{SortId, Store};
use num_bigint::BigUint;
use proptest::prelude::*;

/// An expression that no rule has touched.
#[derive(Clone, Debug)]
enum Plain {
    Number(u32, u32),
    X,
    Y,
    Op(Op, u32, Vec<Plain>),
}

const WIDTH: u32 = 3;

impl Plain {
    fn width(&self) -> u32 {
        match self {
            Plain::Number(_, width) | Plain::Op(_, width, _) => *width,
            Plain::X | Plain::Y => WIDTH,
        }
    }

    fn build(&self, values: &mut Values) -> ValueId {
        match self {
            Plain::Number(number, width) => values.number(*width, &BigUint::from(*number)),
            Plain::X => values.input("x", WIDTH),
            Plain::Y => values.input("y", WIDTH),
            Plain::Op(op, width, args) => {
                let args: Vec<ValueId> = args.iter().map(|arg| arg.build(values)).collect();
                values.apply(*op, *width, &args)
            }
        }
    }

    fn compute(&self, x: u32, y: u32) -> BigUint {
        match self {
            Plain::Number(number, width) => BigUint::from(*number) & ones(*width),
            Plain::X => x.into(),
            Plain::Y => y.into(),
            Plain::Op(op, width, args) => {
                let known: Vec<(BigUint, u32)> =
                    args.iter().map(|arg| (arg.compute(x, y), arg.width())).collect();
                let known: Vec<(&BigUint, u32)> =
                    known.iter().map(|(value, width)| (value, *width)).collect();
                compute(*op, *width, &known)
            }
        }
    }

    /// The same with another width, by one of the operations that do that.
    fn resized(self, width: u32, how: u32) -> Plain {
        let own = self.width();
        if own > width {
            return Plain::Op(Op::Slice(how % (own - width + 1)), width, vec![self]);
        }
        if own == width {
            return self;
        }
        match how % 3 {
            0 => Plain::Op(Op::Sext, width, vec![self]),
            1 => Plain::Op(Op::Concat, width, vec![Plain::Number(0, width - own), self]),
            _ => Plain::Op(Op::Concat, width, vec![self, Plain::Number(how, width - own)]),
        }
    }
}

fn combine(a: Plain, b: Plain, c: Plain, op: u32, how: u32) -> Plain {
    const ALIKE: [Op; 8] =
        [Op::Add, Op::Mul, Op::And, Op::Or, Op::Xor, Op::Shl, Op::Lshr, Op::Ashr];
    let width = a.width();
    let two = |b: Plain| vec![a.clone(), b.resized(width, how)];
    match op {
        0..8 if op >= 5 && how.is_multiple_of(2) => {
            Plain::Op(ALIKE[op as usize], width, vec![a.clone(), b])
        }
        0..8 => Plain::Op(ALIKE[op as usize], width, two(b)),
        8 => Plain::Op(Op::Not, width, vec![a]),
        9..12 => Plain::Op([Op::Eq, Op::Ult, Op::Slt][op as usize - 9], 1, two(b)),
        12 => {
            let mut args = two(b);
            args.insert(0, c.resized(1, how));
            Plain::Op(Op::Ite, width, args)
        }
        13 if width + b.width() <= 9 => Plain::Op(Op::Concat, width + b.width(), vec![a, b]),
        14 => a.resized(how % 6 + 1, how / 6),
        _ => {
            let op = [Op::Udiv, Op::Urem, Op::Sdiv, Op::Srem][how as usize / 2 % 4];
            let by = if how.is_multiple_of(2) {
                b.resized(width, how)
            } else {
                Plain::Number(how, width)
            };
            Plain::Op(op, width, vec![a, by])
        }
    }
}

fn plain() -> impl Strategy<Value = Plain> {
    let leaf = prop_oneof![
        Just(Plain::X),
        Just(Plain::Y),
        (0..8u32).prop_map(|number| Plain::Number(number, WIDTH)),
        (0..64u32, 1..6u32).prop_map(|(number, width)| Plain::Number(number, width)),
    ];
    leaf.prop_recursive(5, 40, 3, |inner| {
        (inner.clone(), inner.clone(), inner, 0..17u32, 0..64u32)
            .prop_map(|(a, b, c, op, how)| combine(a, b, c, op, how))
    })
}

fn input(x: u32, y: u32) -> Input {
    let mut input = Input::default();
    input.values.insert("x".into(), x.into());
    input.values.insert("y".into(), y.into());
    input
}

/// What the normal form of a value gives. Two values with the same one count as equal, so it has to
/// be right even where nobody computes with it.
fn from_polynomial(values: &mut Values, value: ValueId, input: &mut Input) -> BigUint {
    let polynomial = std::sync::Arc::clone(values.polynomial(value));
    let mut sum = BigUint::ZERO;
    for (product, factor) in &polynomial.terms {
        let parts = product.iter().map(|&part| values.evaluate(part, input));
        sum += parts.product::<BigUint>() * factor;
    }
    sum & ones(polynomial.width)
}

proptest! {
    #![proptest_config(ProptestConfig { max_shrink_iters: 20_000, ..ProptestConfig::default() })]

    #[test]
    fn simplified_values_stay_equal(plain in plain()) {
        let mut values = Values::default();
        let value = plain.build(&mut values);
        prop_assert_eq!(values.width(value), plain.width());
        for x in 0..1 << WIDTH {
            for y in 0..1 << WIDTH {
                let found = values.evaluate(value, &mut input(x, y));
                prop_assert_eq!(found, plain.compute(x, y), "x = {}, y = {}", x, y);
                for value in values.all() {
                    let given = &mut input(x, y);
                    let found = from_polynomial(&mut values, value, given);
                    let wanted = values.evaluate(value, given);
                    prop_assert_eq!(found, wanted, "{:?}, x = {}, y = {}", values.node(value), x, y);
                }
            }
        }
    }

    #[test]
    fn replacing_a_value_is_like_changing_the_input(plain in plain(), by in plain()) {
        let mut values = Values::default();
        let by = by.resized(WIDTH, 1);
        let (value, by_value) = (plain.build(&mut values), by.build(&mut values));
        let old = values.input("x", WIDTH);
        let changed = values.replace(value, old, by_value, &mut Default::default());
        for x in 0..1 << WIDTH {
            for y in 0..1 << WIDTH {
                let new = u32::try_from(by.compute(x, y)).unwrap();
                let found = values.evaluate(changed, &mut input(x, y));
                prop_assert_eq!(found, plain.compute(new, y), "x = {}, y = {}", x, y);
            }
        }
    }
}

/// Z3 has to understand every operation as we do. It gets an input and is asked for another result.
#[test]
fn z3_computes_the_same() {
    let options = crate::Options::default();
    let mut runner = proptest::test_runner::TestRunner::default();
    let given = (plain(), 0..1u32 << WIDTH, 0..1u32 << WIDTH);
    let result = runner.run(&given, |(plain, x, y)| {
        let mut interrupted = || false;
        check_z3(&mut Question::new(&options, Rules::default(), &mut interrupted), &plain, x, y)
    });
    result.unwrap_or_else(|error| panic!("{error}"));
}

fn check_z3(question: &mut Question, plain: &Plain, x: u32, y: u32) -> Result<(), TestCaseError> {
    let values = &mut question.context.values;
    let value = plain.build(values);
    let wanted = values.number(plain.width(), &plain.compute(x, y));
    let is_wanted = values.equal(value, wanted);
    let given = [("x", x), ("y", y)].map(|(name, number)| {
        let (input, number) = (values.input(name, WIDTH), values.small(WIDTH, number.into()));
        values.equal(input, number)
    });
    let other = values.not(is_wanted);
    let same = question.possible(&[given[0], given[1], is_wanted], &[]);
    prop_assert!(matches!(same, Possible::Yes(_)), "x = {}, y = {}", x, y);
    let different = question.possible(&[given[0], given[1], other], &[]);
    prop_assert!(matches!(different, Possible::No), "x = {}, y = {}", x, y);
    Ok(())
}

/// Whether an operation has a result for these bits.
fn has_result(hook: &str, bits: [u64; 2]) -> bool {
    let store = &mut Store::new();
    let width = store.small_int(32);
    let args = match hook {
        "BITS.int2float" => [store.int(&bits[0].into()), width],
        "BITS.float2float" => [store.bits(64, &bits[0].into()), width],
        _ => bits.map(|number| store.bits(64, &number.into())),
    };
    let builtin = ferrule_builtins::find(hook).expect("it is in the table");
    let args = &args[..builtin.args];
    let mut call = Call { store, args, sort: SortId(0), width: 0, names: &[] };
    (builtin.run)(&mut call).is_ok()
}

/// A proof takes it for granted that these have a result, so one without would be a wrong "same".
#[test]
fn what_is_called_always_defined_is() {
    let exponent = 0x7ff0_0000_0000_0000;
    let edges = [0, 1, 1 << 52, 1 << 63, exponent, exponent + 1, exponent | 1 << 63, u64::MAX];
    for hook in ALWAYS_DEFINED {
        for bits in edges.iter().flat_map(|&a| edges.map(|b| [a, b])) {
            // A proof asks for a finite float here.
            let is_excused = *hook == "BITS.float2int" && bits[0] & exponent == exponent;
            assert!(is_excused || has_result(hook, bits), "{hook} {bits:x?}");
        }
    }
}

/// Nobody has said about other operations that they always have a result.
#[test]
fn other_operations_stop_at_an_unknown_argument() {
    let mut context = Context::new(Rules::default());
    let store = &mut Store::new();
    let unknown = context.values.input("a", 64);
    let unknown = context.bits_term(store, SortId(0), unknown);
    let args = &[unknown, unknown];
    let mut call = Call { store, args, sort: SortId(0), width: 0, names: &[] };
    assert!(context.in_table("BITS.fadd", &mut call).is_ok());
    assert!(matches!(context.in_table("BITS.udiv", &mut call), Err(Problem::Unknown)));
}

/// Equal formulas become the same value, without any solver.
#[test]
fn mixed_arithmetic_has_one_form() {
    let mut values = Values::default();
    let (x, y) = (values.input("x", 64), values.input("y", 64));
    let (and, or, xor) = (values.and(x, y), values.or(x, y), values.apply(Op::Xor, 64, &[x, y]));
    let sum = values.plus(x, y);
    // x + y = (x ^ y) + 2 * (x & y) = (x | y) + (x & y)
    let twice = values.plus(and, and);
    assert_eq!(values.plus(xor, twice), sum);
    assert_eq!(values.plus(or, and), sum);
}

#[test]
fn a_product_can_be_split_by_common_bits() {
    let mut values = Values::default();
    let [x, y] = ["x", "y"].map(|name| values.input(name, 64));
    let [not_x, not_y] = [x, y].map(|value| values.not(value));
    // x * y = (x & y) * (x | y) + (x & ~y) * (~x & y)
    let common = [values.and(x, y), values.or(x, y)];
    let apart = [values.and(x, not_y), values.and(not_x, y)];
    let [common, apart, product] =
        [common, apart, [x, y]].map(|both| values.apply(Op::Mul, 64, &both));
    assert_eq!(values.plus(common, apart), product);
}

#[test]
fn the_parts_of_a_value_make_it_again() {
    let mut values = Values::default();
    let [x, y] = ["x", "y"].map(|name| values.input(name, 64));
    let product = values.apply(Op::Mul, 64, &[x, y]);
    let halves = [values.part(product, 32, 32), values.part(product, 0, 32)];
    assert_eq!(values.join(&halves), product);
}
