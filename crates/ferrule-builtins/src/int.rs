//! `INT`: integers of any size.

use crate::Builtin;
use crate::call::{Call, Outcome, Problem, check_size};
use ferrule_term::Int;
use num_bigint::{BigInt, Sign};
use std::cmp::Ordering;

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "INT.add", run: |call| exact(call, i64::checked_add, |a, b| a + b) },
    Builtin { hook: "INT.sub", run: |call| exact(call, i64::checked_sub, |a, b| a - b) },
    Builtin { hook: "INT.mul", run: |call| exact(call, i64::checked_mul, |a, b| a * b) },
    Builtin { hook: "INT.tdiv", run: |call| divide(call, i64::checked_div, |a, b| a / b) },
    Builtin { hook: "INT.tmod", run: |call| divide(call, i64::checked_rem, |a, b| a % b) },
    Builtin { hook: "INT.ediv", run: |call| divide(call, i64::checked_div_euclid, euclid_div) },
    Builtin { hook: "INT.emod", run: |call| divide(call, i64::checked_rem_euclid, euclid_rem) },
    Builtin { hook: "INT.and", run: |call| exact(call, |a, b| Some(a & b), |a, b| a & b) },
    Builtin { hook: "INT.or", run: |call| exact(call, |a, b| Some(a | b), |a, b| a | b) },
    Builtin { hook: "INT.xor", run: |call| exact(call, |a, b| Some(a ^ b), |a, b| a ^ b) },
    Builtin {
        hook: "INT.min",
        run: |call| exact(call, |a, b| Some(a.min(b)), |a, b| a.min(b).clone()),
    },
    Builtin {
        hook: "INT.max",
        run: |call| exact(call, |a, b| Some(a.max(b)), |a, b| a.max(b).clone()),
    },
    Builtin { hook: "INT.eq", run: |call| compare(call, Ordering::is_eq) },
    Builtin { hook: "INT.ne", run: |call| compare(call, Ordering::is_ne) },
    Builtin { hook: "INT.lt", run: |call| compare(call, Ordering::is_lt) },
    Builtin { hook: "INT.le", run: |call| compare(call, Ordering::is_le) },
    Builtin { hook: "INT.gt", run: |call| compare(call, Ordering::is_gt) },
    Builtin { hook: "INT.ge", run: |call| compare(call, Ordering::is_ge) },
    Builtin { hook: "INT.not", run: |call| one(call, |a| Ok(!a)) },
    Builtin { hook: "INT.abs", run: |call| one(call, |a| Ok(a.magnitude().clone().into())) },
    Builtin { hook: "INT.log2", run: |call| one(call, log2) },
    Builtin { hook: "INT.shl", run: |call| two(call, shift_left) },
    Builtin { hook: "INT.shr", run: |call| two(call, shift_right) },
    Builtin { hook: "INT.pow", run: |call| two(call, power) },
    Builtin { hook: "INT.powmod", run: power_modulo },
    Builtin { hook: "INT.bitRange", run: |call| bit_range(call, false) },
    Builtin { hook: "INT.signExtendBitRange", run: |call| bit_range(call, true) },
];

/// An operation that is quick for small integers. `small` gives nothing when the result is large.
fn exact(
    call: &mut Call,
    small: fn(i64, i64) -> Option<i64>,
    big: fn(&BigInt, &BigInt) -> BigInt,
) -> Outcome {
    let (a, b) = (call.int(0)?, call.int(1)?);
    if let (Int::Small(a), Int::Small(b)) = (a, b)
        && let Some(value) = small(a, b)
    {
        return Ok(call.store.small_int(value));
    }
    let value = big(&a.to_big(), &b.to_big());
    Ok(call.store.int(&value))
}

fn divide(
    call: &mut Call,
    small: fn(i64, i64) -> Option<i64>,
    big: fn(&BigInt, &BigInt) -> BigInt,
) -> Outcome {
    if call.int(1)? == Int::Small(0) {
        return Err(Problem::Undefined);
    }
    exact(call, small, big)
}

/// The remainder that is never negative.
fn euclid_rem(a: &BigInt, b: &BigInt) -> BigInt {
    let rest = a % b;
    if rest.sign() == Sign::Minus { rest + BigInt::from(b.magnitude().clone()) } else { rest }
}

fn euclid_div(a: &BigInt, b: &BigInt) -> BigInt {
    (a - euclid_rem(a, b)) / b
}

fn compare(call: &mut Call, test: fn(Ordering) -> bool) -> Outcome {
    let (a, b) = (call.int(0)?, call.int(1)?);
    let order = match (a, b) {
        (Int::Small(a), Int::Small(b)) => a.cmp(&b),
        _ => a.to_big().cmp(&b.to_big()),
    };
    call.answer(test(order))
}

fn one(call: &mut Call, run: fn(&BigInt) -> Result<BigInt, Problem>) -> Outcome {
    let value = run(&call.int(0)?.to_big())?;
    Ok(call.store.int(&value))
}

fn two(call: &mut Call, run: fn(&BigInt, &BigInt) -> Result<BigInt, Problem>) -> Outcome {
    let value = run(&call.int(0)?.to_big(), &call.int(1)?.to_big())?;
    Ok(call.store.int(&value))
}

fn log2(a: &BigInt) -> Result<BigInt, Problem> {
    if a.sign() == Sign::Plus { Ok((a.bits() - 1).into()) } else { Err(Problem::Undefined) }
}

/// The distance of a shift. One that is too large for `usize` shifts everything out.
fn distance(b: &BigInt) -> Result<Option<usize>, Problem> {
    if b.sign() == Sign::Minus { Err(Problem::Undefined) } else { Ok(usize::try_from(b).ok()) }
}

fn shift_left(a: &BigInt, b: &BigInt) -> Result<BigInt, Problem> {
    let distance = distance(b)?;
    if a.sign() == Sign::NoSign {
        return Ok(a.clone());
    }
    let distance = distance.ok_or(Problem::TooLarge)?;
    check_size(a.bits().saturating_add(distance as u64))?;
    Ok(a << distance)
}

fn shift_right(a: &BigInt, b: &BigInt) -> Result<BigInt, Problem> {
    // Shifting by more than the length leaves only the sign.
    let distance = distance(b)?.unwrap_or(usize::MAX).min(a.bits() as usize + 1);
    Ok(a >> distance)
}

fn power(a: &BigInt, b: &BigInt) -> Result<BigInt, Problem> {
    if b.sign() == Sign::Minus {
        return Err(Problem::Undefined);
    }
    if a.bits() <= 1 {
        // 0, 1 and -1, for which any exponent is small enough.
        let odd = b.bit(0);
        let zero_exponent = b.sign() == Sign::NoSign;
        return Ok(if zero_exponent || (a.sign() == Sign::Minus && !odd) {
            1.into()
        } else {
            a.clone()
        });
    }
    let exponent = u32::try_from(b).map_err(|_| Problem::TooLarge)?;
    check_size(a.bits().saturating_mul(exponent.into()))?;
    Ok(a.pow(exponent))
}

fn power_modulo(call: &mut Call) -> Outcome {
    let (a, b, c) = (call.int(0)?.to_big(), call.int(1)?.to_big(), call.int(2)?.to_big());
    if c.sign() == Sign::NoSign {
        return Err(Problem::Undefined);
    }
    let modulus = BigInt::from(c.magnitude().clone());
    let value = if b.sign() == Sign::Minus {
        let inverse = a.modinv(&modulus).ok_or(Problem::Undefined)?;
        inverse.modpow(&-b.into_owned(), &modulus)
    } else {
        a.modpow(&b, &modulus)
    };
    Ok(call.store.int(&value))
}

/// Some bits from the middle of an integer in two's complement, read with or without a sign.
fn bit_range(call: &mut Call, signed: bool) -> Outcome {
    let (value, start) = (call.int(0)?.to_big(), call.int(1)?.to_big());
    let length = distance(&call.int(2)?.to_big())?;
    let mut bits = shift_right(&value, &start)?;
    // Most integers fit into the length, however large that is. A negative one read without a sign
    // never does, because its first bits are all 1.
    let negative = bits.sign() == Sign::Minus;
    let used = if negative { (!&bits).bits() } else { bits.bits() } + u64::from(signed);
    let fits = length.is_none_or(|length| used <= length as u64) && (signed || !negative);
    if !fits {
        let length = length.ok_or(Problem::TooLarge)?;
        check_size(length as u64)?;
        let one = BigInt::from(1);
        bits &= (&one << length) - &one;
        if signed && length > 0 && bits.bit(length as u64 - 1) {
            bits -= one << length;
        }
    }
    Ok(call.store.int(&bits))
}
