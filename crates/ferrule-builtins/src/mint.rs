//! `MINT`: machine integers, which have a fixed number of bits.

use crate::Builtin;
use crate::call::{Call, Outcome, Problem};
use num_bigint::{BigInt, Sign};
use std::cmp::Ordering;

pub(crate) const TABLE: &[Builtin] = &[
    Builtin {
        hook: "MINT.integer",
        args: 1,
        run: |call| {
            let value = call.int(0)?.to_big().into_owned();
            Ok(call.store.wrap(call.width, &value))
        },
    },
    Builtin {
        hook: "MINT.uvalue",
        args: 1,
        run: |call| Ok(call.store.int(&call.bits(0)?.unsigned().into())),
    },
    Builtin {
        hook: "MINT.svalue",
        args: 1,
        run: |call| Ok(call.store.int(&call.bits(0)?.signed())),
    },
    Builtin {
        hook: "MINT.bitwidth",
        args: 1,
        run: |call| Ok(call.store.small_int(call.bits(0)?.width.into())),
    },
    Builtin { hook: "MINT.round", args: 1, run: |call| one(call, Unsigned, |a| a) },
    Builtin { hook: "MINT.sext", args: 1, run: |call| one(call, Signed, |a| a) },
    Builtin { hook: "MINT.neg", args: 1, run: |call| one(call, Signed, |a| -a) },
    Builtin { hook: "MINT.not", args: 1, run: |call| one(call, Signed, |a| !a) },
    Builtin { hook: "MINT.add", args: 2, run: |call| two(call, Signed, |a, b| Ok(a + b)) },
    Builtin { hook: "MINT.sub", args: 2, run: |call| two(call, Signed, |a, b| Ok(a - b)) },
    Builtin { hook: "MINT.mul", args: 2, run: |call| two(call, Signed, |a, b| Ok(a * b)) },
    Builtin { hook: "MINT.sdiv", args: 2, run: |call| signed_divide(call, |a, b| a / b) },
    Builtin { hook: "MINT.srem", args: 2, run: |call| signed_divide(call, |a, b| a % b) },
    Builtin {
        hook: "MINT.udiv",
        args: 2,
        run: |call| two(call, Unsigned, |a, b| nonzero(b).map(|b| a / b)),
    },
    Builtin {
        hook: "MINT.urem",
        args: 2,
        run: |call| two(call, Unsigned, |a, b| nonzero(b).map(|b| a % b)),
    },
    Builtin { hook: "MINT.and", args: 2, run: |call| two(call, Signed, |a, b| Ok(a & b)) },
    Builtin { hook: "MINT.or", args: 2, run: |call| two(call, Signed, |a, b| Ok(a | b)) },
    Builtin { hook: "MINT.xor", args: 2, run: |call| two(call, Signed, |a, b| Ok(a ^ b)) },
    Builtin { hook: "MINT.shl", args: 2, run: |call| shift(call, Unsigned, |a, by| a << by) },
    Builtin { hook: "MINT.lshr", args: 2, run: |call| shift(call, Unsigned, |a, by| a >> by) },
    Builtin { hook: "MINT.ashr", args: 2, run: |call| shift(call, Signed, |a, by| a >> by) },
    Builtin { hook: "MINT.pow", args: 2, run: power },
    Builtin { hook: "MINT.smin", args: 2, run: |call| choose(call, Signed, Ordering::is_le) },
    Builtin { hook: "MINT.smax", args: 2, run: |call| choose(call, Signed, Ordering::is_ge) },
    Builtin { hook: "MINT.umin", args: 2, run: |call| choose(call, Unsigned, Ordering::is_le) },
    Builtin { hook: "MINT.umax", args: 2, run: |call| choose(call, Unsigned, Ordering::is_ge) },
    Builtin { hook: "MINT.eq", args: 2, run: |call| compare(call, Unsigned, Ordering::is_eq) },
    Builtin { hook: "MINT.ne", args: 2, run: |call| compare(call, Unsigned, Ordering::is_ne) },
    Builtin { hook: "MINT.slt", args: 2, run: |call| compare(call, Signed, Ordering::is_lt) },
    Builtin { hook: "MINT.sle", args: 2, run: |call| compare(call, Signed, Ordering::is_le) },
    Builtin { hook: "MINT.sgt", args: 2, run: |call| compare(call, Signed, Ordering::is_gt) },
    Builtin { hook: "MINT.sge", args: 2, run: |call| compare(call, Signed, Ordering::is_ge) },
    Builtin { hook: "MINT.ult", args: 2, run: |call| compare(call, Unsigned, Ordering::is_lt) },
    Builtin { hook: "MINT.ule", args: 2, run: |call| compare(call, Unsigned, Ordering::is_le) },
    Builtin { hook: "MINT.ugt", args: 2, run: |call| compare(call, Unsigned, Ordering::is_gt) },
    Builtin { hook: "MINT.uge", args: 2, run: |call| compare(call, Unsigned, Ordering::is_ge) },
    Builtin { hook: "MINT.MInt2bytes", args: 1, run: to_bytes },
    Builtin { hook: "MINT.bytes2MInt", args: 1, run: from_bytes },
];

/// How to read the bits as a number.
#[derive(Clone, Copy)]
pub(crate) enum Reading {
    Signed,
    Unsigned,
}
use Reading::{Signed, Unsigned};

// ponytail: every width goes through `BigInt`; add a path for 64 bits if a profile asks for it.
pub(crate) fn read(call: &Call, index: usize, reading: Reading) -> Result<BigInt, Problem> {
    let bits = call.bits(index)?;
    Ok(match reading {
        Signed => bits.signed(),
        Unsigned => bits.unsigned().into(),
    })
}

pub(crate) fn one(call: &mut Call, reading: Reading, run: fn(BigInt) -> BigInt) -> Outcome {
    let value = run(read(call, 0, reading)?);
    Ok(call.store.wrap(call.width, &value))
}

pub(crate) fn two(
    call: &mut Call,
    reading: Reading,
    run: fn(BigInt, BigInt) -> Result<BigInt, Problem>,
) -> Outcome {
    let value = run(read(call, 0, reading)?, read(call, 1, reading)?)?;
    Ok(call.store.wrap(call.width, &value))
}

pub(crate) fn nonzero(value: BigInt) -> Result<BigInt, Problem> {
    if value.sign() == Sign::NoSign { Err(Problem::Undefined) } else { Ok(value) }
}

/// The quotient of the smallest number and -1 is the only one that doesn't fit. As in C, neither it
/// nor its remainder is defined.
fn signed_divide(call: &mut Call, run: fn(BigInt, BigInt) -> BigInt) -> Outcome {
    let (a, b) = (read(call, 0, Signed)?, nonzero(read(call, 1, Signed)?)?);
    let smallest = -(BigInt::from(1) << call.width) / 2;
    if a == smallest && b == BigInt::from(-1) {
        return Err(Problem::Undefined);
    }
    Ok(call.store.wrap(call.width, &run(a, b)))
}

/// Shifts by less than the width. Nothing else is defined.
fn shift(call: &mut Call, reading: Reading, run: fn(BigInt, u32) -> BigInt) -> Outcome {
    let distance = u32::try_from(call.bits(1)?.unsigned()).ok();
    let distance = distance.filter(|&by| by < call.width).ok_or(Problem::Undefined)?;
    let value = run(read(call, 0, reading)?, distance);
    Ok(call.store.wrap(call.width, &value))
}

fn power(call: &mut Call) -> Outcome {
    let (a, b) = (read(call, 0, Unsigned)?, read(call, 1, Unsigned)?);
    let value = a.modpow(&b, &(BigInt::from(1) << call.width));
    Ok(call.store.wrap(call.width, &value))
}

fn choose(call: &mut Call, reading: Reading, first: fn(Ordering) -> bool) -> Outcome {
    let order = read(call, 0, reading)?.cmp(&read(call, 1, reading)?);
    Ok(call.args[usize::from(!first(order))])
}

pub(crate) fn compare(call: &mut Call, reading: Reading, test: fn(Ordering) -> bool) -> Outcome {
    let order = read(call, 0, reading)?.cmp(&read(call, 1, reading)?);
    call.answer(test(order))
}

/// The bytes of a machine integer, the most significant one first.
fn to_bytes(call: &mut Call) -> Outcome {
    let bits = call.bits(0)?;
    let mut bytes = vec![0; bits.width.div_ceil(8) as usize];
    let digits = bits.unsigned().to_bytes_le();
    for (byte, digit) in bytes.iter_mut().rev().zip(digits) {
        *byte = digit;
    }
    Ok(call.store.bytes(&bytes))
}

fn from_bytes(call: &mut Call) -> Outcome {
    let value = BigInt::from_bytes_be(Sign::Plus, call.bytes(0)?);
    Ok(call.store.wrap(call.width, &value))
}
