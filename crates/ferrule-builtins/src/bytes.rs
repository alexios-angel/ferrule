//! `BYTES`: sequences of bytes.

use crate::Builtin;
use crate::call::{Call, Outcome, Problem};
use ferrule_term::View;
use num_bigint::{BigInt, Sign};

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "BYTES.empty", args: 0, run: |call| Ok(call.store.bytes(&[])) },
    Builtin {
        hook: "BYTES.concat",
        args: 2,
        run: |call| {
            edit(call, |call, bytes| {
                bytes.extend(call.bytes(1)?);
                Ok(())
            })
        },
    },
    Builtin {
        hook: "BYTES.reverse",
        args: 1,
        run: |call| {
            edit(call, |_, bytes| {
                bytes.reverse();
                Ok(())
            })
        },
    },
    Builtin { hook: "BYTES.length", args: 1, run: |call| call.count(call.bytes(0)?.len()) },
    Builtin {
        hook: "BYTES.lengthMInt",
        args: 1,
        run: |call| call.count_bits(call.bytes(0)?.len()),
    },
    Builtin { hook: "BYTES.get", args: 2, run: get },
    Builtin { hook: "BYTES.getMInt", args: 2, run: get },
    Builtin { hook: "BYTES.update", args: 3, run: update },
    Builtin { hook: "BYTES.updateMInt", args: 3, run: update },
    Builtin { hook: "BYTES.substr", args: 3, run: substring },
    Builtin { hook: "BYTES.substrMInt", args: 3, run: substring },
    Builtin { hook: "BYTES.replaceAt", args: 3, run: replace },
    Builtin { hook: "BYTES.replaceAtMInt", args: 3, run: replace },
    Builtin { hook: "BYTES.memset", args: 4, run: fill },
    Builtin { hook: "BYTES.padLeft", args: 3, run: |call| pad(call, true) },
    Builtin { hook: "BYTES.padLeftMInt", args: 3, run: |call| pad(call, true) },
    Builtin { hook: "BYTES.padRight", args: 3, run: |call| pad(call, false) },
    Builtin { hook: "BYTES.padRightMInt", args: 3, run: |call| pad(call, false) },
    Builtin { hook: "BYTES.bytes2string", args: 1, run: to_string },
    Builtin { hook: "BYTES.string2bytes", args: 1, run: from_string },
    Builtin { hook: "BYTES.bytes2hex", args: 1, run: to_hex },
    Builtin { hook: "BYTES.bytes2int", args: 3, run: to_int },
    Builtin { hook: "BYTES.int2bytes", args: 3, run: from_int },
];

/// Changes a copy of the first argument.
fn edit(call: &mut Call, change: fn(&Call, &mut Vec<u8>) -> Result<(), Problem>) -> Outcome {
    let mut bytes = call.bytes(0)?.to_vec();
    change(call, &mut bytes)?;
    Ok(call.store.bytes(&bytes))
}

fn byte(call: &Call, index: usize) -> Result<u8, Problem> {
    u8::try_from(call.place(index)?).map_err(|_| Problem::Undefined)
}

fn get(call: &mut Call) -> Outcome {
    let place = call.place(1)?;
    let byte = *call.bytes(0)?.get(place).ok_or(Problem::Undefined)?;
    match call.view(1) {
        View::Bits(_) => Ok(call.store.wrap(call.width, &byte.into())),
        _ => Ok(call.store.small_int(byte.into())),
    }
}

fn update(call: &mut Call) -> Outcome {
    edit(call, |call, bytes| {
        *bytes.get_mut(call.place(1)?).ok_or(Problem::Undefined)? = byte(call, 2)?;
        Ok(())
    })
}

fn substring(call: &mut Call) -> Outcome {
    let (start, end) = (call.place(1)?, call.place(2)?);
    let bytes = call.bytes(0)?.get(start..end).ok_or(Problem::Undefined)?.to_vec();
    Ok(call.store.bytes(&bytes))
}

fn replace(call: &mut Call) -> Outcome {
    edit(call, |call, bytes| {
        let (start, with) = (call.place(1)?, call.bytes(2)?);
        let end = start.checked_add(with.len()).ok_or(Problem::Undefined)?;
        bytes.get_mut(start..end).ok_or(Problem::Undefined)?.copy_from_slice(with);
        Ok(())
    })
}

/// Changes some bytes to one value, which is given with a sign: from -128 to 127.
fn fill(call: &mut Call) -> Outcome {
    edit(call, |call, bytes| {
        let (start, count) = (call.place(1)?, call.place(2)?);
        let end = start.checked_add(count).ok_or(Problem::Undefined)?;
        let value = i8::try_from(call.int(3)?.to_big().as_ref()).map_err(|_| Problem::Undefined)?;
        bytes.get_mut(start..end).ok_or(Problem::Undefined)?.fill(value.cast_unsigned());
        Ok(())
    })
}

/// Makes the bytes at least this long, with more of one byte.
fn pad(call: &mut Call, left: bool) -> Outcome {
    let (length, byte) = (call.length(1)?, byte(call, 2)?);
    let mut bytes = call.bytes(0)?.to_vec();
    let missing = length.saturating_sub(bytes.len());
    let place = if left { 0 } else { bytes.len() };
    bytes.splice(place..place, std::iter::repeat_n(byte, missing));
    Ok(call.store.bytes(&bytes))
}

/// One character for each byte, with the byte as its code.
fn to_string(call: &mut Call) -> Outcome {
    let text: String = call.bytes(0)?.iter().map(|&byte| char::from(byte)).collect();
    Ok(call.store.string(&text))
}

fn from_string(call: &mut Call) -> Outcome {
    let bytes: Result<Vec<u8>, _> = call.string(0)?.chars().map(u8::try_from).collect();
    Ok(call.store.bytes(&bytes.map_err(|_| Problem::Undefined)?))
}

fn to_hex(call: &mut Call) -> Outcome {
    let text: String = call.bytes(0)?.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(call.store.string(&text))
}

/// Whether an argument is the constructor with this name, such as `littleEndianBytes`.
fn is(call: &Call, index: usize, name: &str) -> Result<bool, Problem> {
    match call.view(index) {
        View::App { symbol, .. } => Ok(call.name(symbol) == name),
        _ => Err(Problem::Unknown),
    }
}

fn to_int(call: &mut Call) -> Outcome {
    let bytes = call.bytes(0)?;
    let little = is(call, 1, "littleEndianBytes")?;
    let value = match (little, is(call, 2, "signedBytes")?) {
        (true, true) => BigInt::from_signed_bytes_le(bytes),
        (false, true) => BigInt::from_signed_bytes_be(bytes),
        (true, false) => BigInt::from_bytes_le(Sign::Plus, bytes),
        (false, false) => BigInt::from_bytes_be(Sign::Plus, bytes),
    };
    Ok(call.store.int(&value))
}

/// The lowest bytes of an integer in two's complement.
fn from_int(call: &mut Call) -> Outcome {
    let length = call.length(0)?;
    let value = call.int(1)?.to_big();
    let sign = if value.sign() == Sign::Minus { 0xff } else { 0 };
    let mut bytes = value.to_signed_bytes_le();
    bytes.resize(length, sign);
    if !is(call, 2, "littleEndianBytes")? {
        bytes.reverse();
    }
    Ok(call.store.bytes(&bytes))
}
