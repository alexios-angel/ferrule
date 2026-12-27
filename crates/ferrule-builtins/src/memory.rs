//! `MEMORY`: bytes at addresses, written over the bytes that were there at the start.
//!
//! A definition declares two constructors for it. `filled(B)` has the same byte everywhere, and
//! `memory(START, WRITTEN)` has another memory below a map from addresses to bytes.

use crate::Builtin;
use crate::bits::width;
use crate::call::{Call, Outcome, Problem, check_size};
use ferrule_term::{Collection, SymbolId, TermId, View};
use num_bigint::{BigInt, BigUint};

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "MEMORY.load", args: 4, run: load },
    Builtin { hook: "MEMORY.store", args: 4, run: store },
    Builtin { hook: "MEMORY.put", args: 3, run: put },
    Builtin { hook: "MEMORY.exchange", args: 3, run: exchange },
];

/// One layer of a memory: its symbol, what is below, and what was written.
fn layer(call: &Call, memory: TermId) -> Option<(SymbolId, TermId, Collection)> {
    let View::App { symbol, args: &[below, written] } = call.store.view(memory) else {
        return None;
    };
    let View::Map(written) = call.store.view(written) else { return None };
    (call.name(symbol) == "memory").then_some((symbol, below, written))
}

/// The byte at an address. An address that isn't known could be any of those that were written.
fn byte(call: &Call, mut memory: TermId, address: TermId) -> Result<BigUint, Problem> {
    while let Some((_, below, written)) = layer(call, memory) {
        if let Some(found) = call.store.get(written, address) {
            return number(call, found);
        }
        if call.store.has_unknown_keys(written) {
            return Err(Problem::Unknown);
        }
        memory = below;
    }
    match call.store.view(memory) {
        View::App { symbol, args: &[byte] } if call.name(symbol) == "filled" => number(call, byte),
        _ => Err(Problem::Unknown),
    }
}

fn number(call: &Call, byte: TermId) -> Result<BigUint, Problem> {
    match call.store.view(byte) {
        View::Bits(bits) if bits.width == 8 => Ok(bits.unsigned()),
        _ => Err(Problem::Unknown),
    }
}

/// So many addresses from this one on. After the last one comes the first.
fn addresses(call: &mut Call, index: usize, count: usize) -> Result<Vec<TermId>, Problem> {
    check_size(count as u64)?;
    let first = call.bits(index)?;
    let (width, first) = (first.width, BigInt::from(first.unsigned()));
    Ok((0..count).map(|offset| call.store.wrap(width, &(&first + offset))).collect())
}

/// `load(MEMORY, ADDRESS, WIDTH, BIG)`: the bits from an address on, the first byte being the most
/// significant one if `BIG` is true.
fn load(call: &mut Call) -> Outcome {
    let (width, is_big) = (width(call, 2)?, call.bool(3)?);
    if width % 8 != 0 {
        return Err(Problem::Undefined);
    }
    let mut addresses = addresses(call, 1, width as usize / 8)?;
    if !is_big {
        addresses.reverse();
    }
    let mut value = BigUint::ZERO;
    for address in addresses {
        value = value << 8 | byte(call, call.args[0], address)?;
    }
    Ok(call.store.bits(width, &value))
}

/// `store(MEMORY, ADDRESS, VALUE, BIG)`.
fn store(call: &mut Call) -> Outcome {
    let (value, is_big) = (call.bits(2)?, call.bool(3)?);
    if value.width % 8 != 0 {
        return Err(Problem::Undefined);
    }
    let mut bytes = value.unsigned().to_bytes_le();
    bytes.resize(value.width as usize / 8, 0);
    if is_big {
        bytes.reverse();
    }
    write(call, &bytes)
}

/// `put(MEMORY, ADDRESS, BYTES)`.
fn put(call: &mut Call) -> Outcome {
    let bytes = call.bytes(2)?.to_vec();
    write(call, &bytes)
}

/// `exchange(OLD, NEW, ARGUMENTS)`: what the memory is after a call with these arguments, if `NEW`
/// is everything that the called function can leave there.
fn exchange(call: &mut Call) -> Outcome {
    // Only whoever knows what `NEW` stands for can say what it leaves alone.
    layer(call, call.args[1]).ok_or(Problem::Unknown)?;
    Ok(call.args[1])
}

fn write(call: &mut Call, bytes: &[u8]) -> Outcome {
    let (symbol, below, mut written) = layer(call, call.args[0]).ok_or(Problem::Unknown)?;
    if call.store.has_unknown_keys(written) {
        return Err(Problem::Unknown);
    }
    let mut map = None;
    for (address, &byte) in addresses(call, 1, bytes.len())?.into_iter().zip(bytes) {
        let byte = call.store.bits(8, &byte.into());
        let next = call.store.insert_entry(written, address, byte);
        let View::Map(inside) = call.store.view(next) else { unreachable!("it was a map before") };
        (written, map) = (inside, Some(next));
    }
    Ok(map.map_or(call.args[0], |map| call.store.app(symbol, &[below, map])))
}
