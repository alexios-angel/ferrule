//! Every small number is tried for the rules about division, because a wrong one makes code count
//! as equal that isn't.

use crate::input::Input;
use crate::op::{Op, ones};
use crate::value::{ValueId, Values};
use num_bigint::BigUint;

fn given(x: u64) -> Input {
    let mut input = Input::default();
    input.values.insert("x".into(), x.into());
    input
}

fn number(value: u64) -> BigUint {
    value.into()
}

/// A number of `width` bits as one with a sign.
fn with_sign(value: u64, width: u32) -> i64 {
    let value = i64::try_from(value).unwrap();
    if value >> (width - 1) == 1 { value - (1 << width) } else { value }
}

fn cut(value: i64, width: u32) -> u64 {
    value.rem_euclid(1 << width).try_into().unwrap()
}

/// Asks for a value under every input. Each value's sum must be right too, since that is what gets
/// compared.
fn check(
    values: &mut Values,
    value: ValueId,
    inputs: u32,
    what: &str,
    wanted: impl Fn(u64) -> u64,
) {
    for x in 0..1 << inputs {
        let found = values.evaluate(value, &mut given(x));
        assert_eq!(found, number(wanted(x)), "{what}, x = {x}");
        let input = &mut given(x);
        let polynomial = std::sync::Arc::clone(values.polynomial(value));
        let mut sum = BigUint::ZERO;
        for (product, factor) in &polynomial.terms {
            let parts = product.iter().map(|&part| values.evaluate(part, input));
            sum += parts.product::<BigUint>() * factor;
        }
        assert_eq!(sum & ones(polynomial.width), found, "the sum of {what}, x = {x}");
    }
}

/// `x * factor`, where `x` is a narrower number.
fn product(values: &mut Values, [own, whole]: [u32; 2], factor: u64, op: Op) -> ValueId {
    let x = values.input("x", own);
    let wide = match op {
        Op::Sext => values.resize_signed(x, whole),
        _ => values.resize(x, whole),
    };
    let by = values.number(whole, &number(factor));
    values.apply(Op::Mul, whole, &[wide, by])
}

/// All bits from every position of a product with a narrower number.
fn check_product(own: u32, whole: u32, factor: u64, op: Op) {
    let mut values = Values::default();
    let product = product(&mut values, [own, whole], factor, op);
    let wanted = |x| factor * if op == Op::Sext { cut(with_sign(x, own), whole) } else { x };
    for (low, width) in (0..whole).flat_map(|low| (1..=whole - low).map(move |w| (low, w))) {
        let part = values.part(product, low, width);
        let what = format!("bits {low}+{width} of {op:?} x * {factor}, {own} in {whole}");
        check(&mut values, part, own, &what, |x| (wanted(x) >> low) & ((1 << width) - 1));
    }
}

#[test]
fn parts_of_products_stay_equal() {
    for (own, whole) in [(2, 5), (3, 6), (3, 7), (4, 8)] {
        for factor in 0..1u64 << whole {
            check_product(own, whole, factor, Op::Concat);
            check_product(own, whole, factor, Op::Sext);
        }
    }
}

/// `((x - t) >> 1) + t >> s`, where `t` is the front of `x * factor`.
fn check_sum(own: u32, factor: u64) {
    let mut values = Values::default();
    let product = product(&mut values, [own, 2 * own], factor, Op::Concat);
    let front = values.part(product, own, own);
    let x = values.input("x", own);
    let sum = half_of_rest(&mut values, x, front);
    let wanted = |x: u64| {
        let front = (x * factor) >> own;
        let sum = (cut(x as i64 - front as i64, own) >> 1) + front;
        sum & ((1 << own) - 1)
    };
    for low in 0..own {
        let part = values.part(sum, low, own - low);
        check(&mut values, part, own, &format!("{factor} >> {low}"), |x| wanted(x) >> low);
    }
}

fn half_of_rest(values: &mut Values, x: ValueId, front: ValueId) -> ValueId {
    let width = values.width(x);
    let rest = values.minus(x, front);
    let half = values.part(rest, 1, width - 1);
    let half = values.resize(half, width);
    values.plus(half, front)
}

#[test]
fn sums_that_avoid_a_long_factor_stay_equal() {
    for own in 3..=5 {
        (0..1u64 << own).for_each(|factor| check_sum(own, factor));
    }
}

fn divided(x: u64, by: u64, own: u32, whole: u32, op: Op) -> u64 {
    if op == Op::Udiv {
        return x.checked_div(by).unwrap_or((1 << whole) - 1);
    }
    let (x, by) = (with_sign(x, own), with_sign(by, own));
    cut(x.checked_div(by).unwrap_or(if x < 0 { 1 } else { -1 }), whole)
}

/// A division of numbers that have been made wider, and then parts of the result.
fn check_division(op: Op, by: u64, own: u32, whole: u32) {
    let mut values = Values::default();
    let x = values.input("x", own);
    let small = values.number(own, &number(by));
    let args = [x, small].map(|value| match op {
        Op::Udiv => values.resize(value, whole),
        _ => values.resize_signed(value, whole),
    });
    let quotient = values.apply(op, whole, &args);
    for width in 1..=whole {
        let part = values.part(quotient, 0, width);
        let what = format!("{width} bits of {op:?} x / {by}, {own} in {whole}");
        let wanted = |x| divided(x, by, own, whole, op) & ((1 << width) - 1);
        check(&mut values, part, own, &what, wanted);
    }
}

#[test]
fn divisions_by_numbers_stay_equal() {
    for (own, whole) in [(3, 3), (4, 4), (3, 6), (4, 7), (5, 5)] {
        for by in 0..1u64 << own {
            check_division(Op::Udiv, by, own, whole);
            check_division(Op::Sdiv, by, own, whole);
        }
    }
}

#[test]
fn a_division_after_a_division_stays_equal() {
    for (first, second) in (1..32).flat_map(|first| (1..32).map(move |second| (first, second))) {
        let mut values = Values::default();
        let x = values.input("x", 5);
        let once = values.quotient(x, &number(first));
        let twice = values.quotient(once, &number(second));
        check(&mut values, twice, 5, &format!("x / {first} / {second}"), |x| x / first / second);
    }
}

/// The front of a product, as compilers compute it: `x * factor >> low`.
fn front(values: &mut Values, wide: ValueId, factor: u64, low: u32) -> ValueId {
    let by = values.small(64, factor);
    let product = values.apply(Op::Mul, 64, &[wide, by]);
    values.part(product, low, 64 - low)
}

/// What gcc 13 writes for `x / 10` and `x / 7` without signs.
#[test]
fn the_shapes_of_compilers_are_divisions() {
    let mut values = Values::default();
    let x = values.input("x", 32);
    let [ten, seven] = [10, 7].map(|by| values.small(32, by));
    let wide = values.resize(x, 64);
    let tenth = front(&mut values, wide, 0xcccc_cccd, 35);
    let tenth = values.resize(tenth, 32);
    assert_eq!(tenth, values.apply(Op::Udiv, 32, &[x, ten]));
    let high = front(&mut values, wide, 0x2492_4925, 32);
    let sum = half_of_rest(&mut values, x, high);
    let seventh = values.part(sum, 2, 30);
    assert_eq!(values.resize(seventh, 32), values.apply(Op::Udiv, 32, &[x, seven]));
}

/// The same with signs.
#[test]
fn the_shapes_of_compilers_are_divisions_with_signs() {
    let mut values = Values::default();
    let x = values.input("x", 32);
    let [ten, seven] = [10, 7].map(|by| values.small(32, by));
    let wide = values.resize_signed(x, 64);
    let sign = values.part(x, 31, 1);
    let sign = values.resize_signed(sign, 32);
    let tenth = front(&mut values, wide, 0x6666_6667, 34);
    let tenth = values.resize_signed(tenth, 32);
    let tenth = values.minus(tenth, sign);
    assert_eq!(tenth, values.apply(Op::Sdiv, 32, &[x, ten]));
    let high = front(&mut values, wide, 0xffff_ffff_9249_2493, 32);
    let sum = values.plus(high, x);
    let seventh = values.part(sum, 2, 30);
    let seventh = values.resize_signed(seventh, 32);
    let seventh = values.minus(seventh, sign);
    assert_eq!(seventh, values.apply(Op::Sdiv, 32, &[x, seven]));
}

/// `a * x + b * y + c` in 5 bits, where `x` has 2 bits with a sign and `y` has 2 without.
fn small_sum(values: &mut Values, factors: [u64; 2], offset: u64) -> ValueId {
    let both = values.input("x", 4);
    let (x, y) = (values.part(both, 0, 2), values.part(both, 2, 2));
    let wide = [values.resize_signed(x, 5), values.resize(y, 5)];
    let mut sum = values.small(5, offset);
    for (part, factor) in wide.into_iter().zip(factors) {
        let by = values.small(5, factor);
        let product = values.apply(Op::Mul, 5, &[part, by]);
        sum = values.plus(sum, product);
    }
    sum
}

/// Such a sum, made wider with its sign.
fn check_wider_sum(factors: [u64; 2], offset: u64) {
    let mut values = Values::default();
    let sum = small_sum(&mut values, factors, offset);
    let wider = values.resize_signed(sum, 8);
    let what = format!("{factors:?} and {offset}");
    let sum_of = |both: u64| {
        let (x, y) = (cut(with_sign(both & 3, 2), 5), both >> 2);
        (x * factors[0] + y * factors[1] + offset) & 31
    };
    check(&mut values, wider, 4, &what, |both| cut(with_sign(sum_of(both), 5), 8));
}

/// A sum may only be taken apart when it can't overflow.
#[test]
fn wider_sums_stay_equal() {
    for factors in (0..32).flat_map(|a| (0..32).map(move |b| [a, b])) {
        (0..32).for_each(|offset| check_wider_sum(factors, offset));
    }
}
