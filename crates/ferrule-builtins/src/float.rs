//! Floating-point numbers as their bits, in the formats of IEEE 754 and in the x87's 80 bits. The
//! number of bits says which format it is.
//!
//! Every result is rounded to the nearest, and to the even one of two. If it isn't a number, its
//! bits are always the same, whatever the arguments were. Real processors differ there.

use crate::Builtin;
use crate::bits::width;
use crate::call::{Call, Outcome, Problem};
use num_bigint::{BigInt, BigUint};
use rustc_apfloat::ieee::{Double, Half, Quad, Single, X87DoubleExtended};
use rustc_apfloat::{Float, FloatConvert, Round, StatusAnd};

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "BITS.fadd", args: 2, run: |call| math(call, Math::Add) },
    Builtin { hook: "BITS.fsub", args: 2, run: |call| math(call, Math::Sub) },
    Builtin { hook: "BITS.fmul", args: 2, run: |call| math(call, Math::Mul) },
    Builtin { hook: "BITS.fdiv", args: 2, run: |call| math(call, Math::Div) },
    Builtin { hook: "BITS.fneg", args: 1, run: |call| math(call, Math::Neg) },
    Builtin { hook: "BITS.fabs", args: 1, run: |call| math(call, Math::Abs) },
    Builtin { hook: "BITS.fsqrt", args: 1, run: |call| math(call, Math::Sqrt) },
    Builtin { hook: "BITS.fceil", args: 1, run: |call| round(call, Round::TowardPositive) },
    Builtin { hook: "BITS.ffloor", args: 1, run: |call| round(call, Round::TowardNegative) },
    Builtin { hook: "BITS.ftrunc", args: 1, run: |call| round(call, Round::TowardZero) },
    Builtin { hook: "BITS.fround", args: 1, run: |call| round(call, Round::NearestTiesToEven) },
    Builtin { hook: "BITS.feq", args: 2, run: |call| test(call, Test::Equal) },
    Builtin { hook: "BITS.flt", args: 2, run: |call| test(call, Test::Less) },
    Builtin { hook: "BITS.fle", args: 2, run: |call| test(call, Test::LessOrEqual) },
    Builtin { hook: "BITS.fnan", args: 1, run: |call| test(call, Test::NotANumber) },
    Builtin { hook: "BITS.ffinite", args: 1, run: |call| test(call, Test::Finite) },
    Builtin { hook: "BITS.float2int", args: 1, run: to_int },
    Builtin { hook: "BITS.int2float", args: 2, run: from_int },
    Builtin { hook: "BITS.float2float", args: 2, run: convert },
];

/// Calls a function that is written for any format with the one that has this many bits.
macro_rules! in_format {
    ($width:expr, $run:ident($($arg:expr),*)) => {
        match $width {
            16 => Ok($run::<Half>($($arg),*)),
            32 => Ok($run::<Single>($($arg),*)),
            64 => Ok($run::<Double>($($arg),*)),
            80 => Ok($run::<X87DoubleExtended>($($arg),*)),
            128 => Ok($run::<Quad>($($arg),*)),
            _ => Err(Problem::Undefined),
        }
    };
}

#[derive(Clone, Copy)]
enum Math {
    Add,
    Sub,
    Mul,
    Div,
    Neg,
    Abs,
    Sqrt,
}

#[derive(Clone, Copy)]
enum Test {
    Equal,
    Less,
    LessOrEqual,
    NotANumber,
    Finite,
}

/// The bits of an argument, and how many there are. No format has more than 128.
fn read(call: &Call, index: usize) -> Result<(u128, u32), Problem> {
    let bits = call.bits(index)?;
    Ok((u128::try_from(bits.unsigned()).map_err(|_| Problem::Undefined)?, bits.width))
}

/// The first argument, the second one if there is one, and the width of both.
fn read_all(call: &Call) -> Result<(u128, u128, u32), Problem> {
    let (a, width) = read(call, 0)?;
    let (b, other) = if call.args.len() > 1 { read(call, 1)? } else { (0, width) };
    if width == other { Ok((a, b, width)) } else { Err(Problem::Undefined) }
}

fn write(call: &mut Call, width: u32, bits: u128) -> Outcome {
    Ok(call.store.bits(width, &BigUint::from(bits)))
}

/// The bits of a result. What isn't a number always gets the same ones.
fn finish<F: Float>(value: F) -> u128 {
    if value.is_nan() { F::NAN.to_bits() } else { value.to_bits() }
}

fn math(call: &mut Call, kind: Math) -> Outcome {
    let (a, b, width) = read_all(call)?;
    let sign = 1 << (width - 1);
    let bits = match kind {
        // These two only touch the sign, even of what isn't a number.
        Math::Neg => in_format!(width, bits_of(a ^ sign))?,
        Math::Abs => in_format!(width, bits_of(a & !sign))?,
        Math::Sqrt => in_format!(width, root(a, width))?,
        _ => in_format!(width, arithmetic(kind, a, b))?,
    };
    write(call, width, bits)
}

fn bits_of<F: Float>(bits: u128) -> u128 {
    F::from_bits(bits).to_bits()
}

fn arithmetic<F: Float>(kind: Math, a: u128, b: u128) -> u128 {
    let (a, b) = (F::from_bits(a), F::from_bits(b));
    let StatusAnd { value, .. } = match kind {
        Math::Add => a + b,
        Math::Sub => a - b,
        Math::Mul => a * b,
        _ => a / b,
    };
    finish(value)
}

/// How many bits of a number each format keeps.
fn precision(width: u32) -> i32 {
    match width {
        16 => 11,
        32 => 24,
        64 => 53,
        80 => 64,
        _ => 113,
    }
}

/// The square root, from the root of a large enough integer. One more bit says whether something
/// is left over, and that is all it takes to round in the right way.
fn root<F: Float>(bits: u128, width: u32) -> u128 {
    let value = F::from_bits(bits);
    if value.is_zero() || value.is_pos_infinity() {
        return bits;
    }
    if value.is_nan() || value.is_negative() {
        return F::NAN.to_bits();
    }
    let precision = precision(width);
    let (integer, exponent) = integer_part(value, precision);
    // The root of `integer * 2^shift` has at least two bits more than the format keeps.
    let shift = precision + 5 + (exponent + precision + 5) % 2;
    let shifted = integer << shift;
    let root = shifted.sqrt();
    let is_exact = &root * &root == shifted;
    let digits =
        u128::try_from(root).expect("it has half as many bits") << 1 | u128::from(!is_exact);
    let rounded = F::from_u128_r(digits, Round::NearestTiesToEven).value;
    finish(rounded.scalbn((exponent - shift) / 2 - 1))
}

/// A finite number that isn't zero, without its sign, as an integer times a power of two.
fn integer_part<F: Float>(value: F, precision: i32) -> (BigUint, i32) {
    let exponent = value.ilogb() - (precision - 1);
    let mut is_exact = false;
    let integer = value.abs().scalbn(-exponent).to_u128_r(128, Round::TowardZero, &mut is_exact);
    debug_assert!(is_exact, "a format keeps no more bits than this");
    (integer.value.into(), exponent)
}

fn round(call: &mut Call, mode: Round) -> Outcome {
    fn rounded<F: Float>(bits: u128, mode: Round) -> u128 {
        finish(F::from_bits(bits).round_to_integral(mode).value)
    }
    let (bits, width) = read(call, 0)?;
    let bits = in_format!(width, rounded(bits, mode))?;
    write(call, width, bits)
}

fn test(call: &mut Call, kind: Test) -> Outcome {
    fn holds<F: Float>(kind: Test, a: u128, b: u128) -> bool {
        let (a, b) = (F::from_bits(a), F::from_bits(b));
        match kind {
            Test::Equal => a == b,
            Test::Less => a < b,
            Test::LessOrEqual => a <= b,
            Test::NotANumber => a.is_nan(),
            Test::Finite => a.is_finite(),
        }
    }
    let (a, b, width) = read_all(call)?;
    call.answer(in_format!(width, holds(kind, a, b))?)
}

/// The integer that is left without the fraction. There is none for an infinity or for what isn't a
/// number.
fn to_int(call: &mut Call) -> Outcome {
    fn integer<F: Float>(bits: u128, precision: i32) -> Option<BigInt> {
        let value = F::from_bits(bits);
        if !value.is_finite() {
            return None;
        }
        if value.is_zero() {
            return Some(BigInt::ZERO);
        }
        let (integer, exponent) = integer_part(value, precision);
        let integer =
            if exponent < 0 { integer >> exponent.unsigned_abs() } else { integer << exponent };
        Some(if value.is_negative() { -BigInt::from(integer) } else { integer.into() })
    }
    let (bits, width) = read(call, 0)?;
    let value = in_format!(width, integer(bits, precision(width)))?.ok_or(Problem::Undefined)?;
    Ok(call.store.int(&value))
}

fn from_int(call: &mut Call) -> Outcome {
    fn rounded<F: Float>(value: i128) -> u128 {
        F::from_i128_r(value, Round::NearestTiesToEven).value.to_bits()
    }
    let width = width(call, 1)?;
    let value = i128::try_from(&*call.int(0)?.to_big()).map_err(|_| Problem::TooLarge)?;
    let bits = in_format!(width, rounded(value))?;
    write(call, width, bits)
}

fn convert(call: &mut Call) -> Outcome {
    /// Every format fits into the largest one, so a way through that rounds only once.
    fn widen<F: Float + FloatConvert<Quad>>(bits: u128) -> Quad {
        F::from_bits(bits).convert(&mut false).value
    }
    fn narrow<F: Float>(value: Quad) -> u128
    where
        Quad: FloatConvert<F>,
    {
        let converted: StatusAnd<F> = value.convert(&mut false);
        finish(converted.value)
    }
    let (bits, from) = read(call, 0)?;
    let to = width(call, 1)?;
    let value = in_format!(from, widen(bits))?;
    let bits = in_format!(to, narrow(value))?;
    write(call, to, bits)
}
