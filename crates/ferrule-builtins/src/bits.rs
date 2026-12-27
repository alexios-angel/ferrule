//! `BITS`: machine integers that carry their own number of bits, for code whose widths are only
//! known when it is there. K has nothing like them.

use crate::Builtin;
use crate::call::{Call, Outcome, Problem};
use crate::mint::Reading::{self, Signed, Unsigned};
use crate::mint::{compare, nonzero, one, read, two};
use num_bigint::{BigInt, BigUint};
use std::cmp::Ordering;

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "BITS.bits", args: 2, run: make },
    Builtin {
        hook: "BITS.unsigned",
        args: 1,
        run: |call| Ok(call.store.int(&call.bits(0)?.unsigned().into())),
    },
    Builtin {
        hook: "BITS.signed",
        args: 1,
        run: |call| Ok(call.store.int(&call.bits(0)?.signed())),
    },
    Builtin {
        hook: "BITS.width",
        args: 1,
        run: |call| Ok(call.store.small_int(call.bits(0)?.width.into())),
    },
    Builtin { hook: "BITS.zext", args: 2, run: |call| resize(call, Unsigned, Ordering::is_ge) },
    Builtin { hook: "BITS.sext", args: 2, run: |call| resize(call, Signed, Ordering::is_ge) },
    Builtin { hook: "BITS.truncate", args: 2, run: |call| resize(call, Signed, Ordering::is_le) },
    Builtin { hook: "BITS.slice", args: 3, run: slice },
    Builtin { hook: "BITS.concat", args: 2, run: concat },
    Builtin {
        hook: "BITS.neg",
        args: 1,
        run: |call| alike(call, |call| one(call, Signed, |a| -a)),
    },
    Builtin {
        hook: "BITS.not",
        args: 1,
        run: |call| alike(call, |call| one(call, Signed, |a| !a)),
    },
    Builtin { hook: "BITS.add", args: 2, run: |call| math(call, Signed, |a, b| Ok(a + b)) },
    Builtin { hook: "BITS.sub", args: 2, run: |call| math(call, Signed, |a, b| Ok(a - b)) },
    Builtin { hook: "BITS.mul", args: 2, run: |call| math(call, Signed, |a, b| Ok(a * b)) },
    Builtin {
        hook: "BITS.udiv",
        args: 2,
        run: |call| math(call, Unsigned, |a, b| nonzero(b).map(|b| a / b)),
    },
    Builtin {
        hook: "BITS.urem",
        args: 2,
        run: |call| math(call, Unsigned, |a, b| nonzero(b).map(|b| a % b)),
    },
    // The smallest number divided by -1 is itself again, as in SMT-LIB.
    Builtin {
        hook: "BITS.sdiv",
        args: 2,
        run: |call| math(call, Signed, |a, b| nonzero(b).map(|b| a / b)),
    },
    Builtin {
        hook: "BITS.srem",
        args: 2,
        run: |call| math(call, Signed, |a, b| nonzero(b).map(|b| a % b)),
    },
    Builtin { hook: "BITS.and", args: 2, run: |call| math(call, Signed, |a, b| Ok(a & b)) },
    Builtin { hook: "BITS.or", args: 2, run: |call| math(call, Signed, |a, b| Ok(a | b)) },
    Builtin { hook: "BITS.xor", args: 2, run: |call| math(call, Signed, |a, b| Ok(a ^ b)) },
    Builtin { hook: "BITS.shl", args: 2, run: |call| shift(call, Unsigned, |a, by| a << by) },
    Builtin { hook: "BITS.lshr", args: 2, run: |call| shift(call, Unsigned, |a, by| a >> by) },
    Builtin { hook: "BITS.ashr", args: 2, run: |call| shift(call, Signed, |a, by| a >> by) },
    Builtin { hook: "BITS.eq", args: 2, run: |call| test(call, Unsigned, Ordering::is_eq) },
    Builtin { hook: "BITS.ult", args: 2, run: |call| test(call, Unsigned, Ordering::is_lt) },
    Builtin { hook: "BITS.ule", args: 2, run: |call| test(call, Unsigned, Ordering::is_le) },
    Builtin { hook: "BITS.slt", args: 2, run: |call| test(call, Signed, Ordering::is_lt) },
    Builtin { hook: "BITS.sle", args: 2, run: |call| test(call, Signed, Ordering::is_le) },
    Builtin { hook: "BITS.pick", args: 3, run: pick },
    Builtin { hook: "BITS.popcount", args: 1, run: |call| count(call, |a, _| a.count_ones()) },
    Builtin {
        hook: "BITS.lzcount",
        args: 1,
        run: |call| count(call, |a, width| u64::from(width) - a.bits()),
    },
];

/// The widest machine integer. Vector registers have up to 2,048 bits, and a wrong width should
/// not fill the memory.
const WIDEST: usize = 1 << 16;

/// A number of bits that a definition asks for.
pub(crate) fn width(call: &Call, index: usize) -> Result<u32, Problem> {
    let width = call.place(index)?;
    if !(1..=WIDEST).contains(&width) {
        return Err(Problem::Undefined);
    }
    Ok(u32::try_from(width).expect("it was just compared"))
}

fn make(call: &mut Call) -> Outcome {
    let width = width(call, 1)?;
    let value = call.int(0)?.to_big().into_owned();
    Ok(call.store.wrap(width, &value))
}

/// Changes the width. `fits` compares the new one with the old one, so that nobody extends by
/// mistake where they wanted to cut something off.
fn resize(call: &mut Call, reading: Reading, fits: fn(Ordering) -> bool) -> Outcome {
    let width = width(call, 1)?;
    let value = read(call, 0, reading)?;
    if !fits(width.cmp(&call.bits(0)?.width)) {
        return Err(Problem::Undefined);
    }
    Ok(call.store.wrap(width, &value))
}

/// `slice(V, LOW, WIDTH)`: some bits from the middle.
fn slice(call: &mut Call) -> Outcome {
    let (low, width) = (call.place(1)?, width(call, 2)?);
    let bits = call.bits(0)?;
    if low + width as usize > bits.width as usize {
        return Err(Problem::Undefined);
    }
    let value = BigInt::from(bits.unsigned() >> low);
    Ok(call.store.wrap(width, &value))
}

/// The first argument gives the upper bits.
fn concat(call: &mut Call) -> Outcome {
    let (high, low) = (call.bits(0)?, call.bits(1)?);
    let width = high.width + low.width;
    if width as usize > WIDEST {
        return Err(Problem::TooLarge);
    }
    let value = high.unsigned() << low.width | low.unsigned();
    Ok(call.store.bits(width, &value))
}

/// Runs an operation of [`crate::mint`] with the width of the arguments, which must all have it.
fn alike(call: &mut Call, run: impl Fn(&mut Call) -> Outcome) -> Outcome {
    call.width = call.bits(0)?.width;
    for index in 1..call.args.len() {
        if call.bits(index)?.width != call.width {
            return Err(Problem::Undefined);
        }
    }
    run(call)
}

fn math(
    call: &mut Call,
    reading: Reading,
    run: fn(BigInt, BigInt) -> Result<BigInt, Problem>,
) -> Outcome {
    alike(call, |call| two(call, reading, run))
}

fn test(call: &mut Call, reading: Reading, is_so: fn(Ordering) -> bool) -> Outcome {
    alike(call, |call| compare(call, reading, is_so))
}

/// Shifts by any distance, which can have another width. Past the end only zeros or copies of the
/// sign are left. A language in which that is undefined has to say so itself.
fn shift(call: &mut Call, reading: Reading, run: fn(BigInt, u32) -> BigInt) -> Outcome {
    let width = call.bits(0)?.width;
    let distance = u32::try_from(call.bits(1)?.unsigned()).unwrap_or(width).min(width);
    let value = run(read(call, 0, reading)?, distance);
    Ok(call.store.wrap(width, &value))
}

/// `pick(CONDITION, A, B)`: `A` if the condition holds, and otherwise `B`.
fn pick(call: &mut Call) -> Outcome {
    if call.bits(1)?.width != call.bits(2)?.width {
        return Err(Problem::Undefined);
    }
    Ok(call.args[if call.bool(0)? { 1 } else { 2 }])
}

fn count(call: &mut Call, run: fn(BigUint, u32) -> u64) -> Outcome {
    let bits = call.bits(0)?;
    let (width, number) = (bits.width, run(bits.unsigned(), bits.width));
    Ok(call.store.wrap(width, &number.into()))
}
