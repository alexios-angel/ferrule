//! Whether the proposed program touches memory that the original leaves alone.
//!
//! Nobody knows which addresses can be used at all. If the original used one, it can be used.

use ferrule_symbolic::{Access, Frame, Place, State, ValueId, Values};
use std::collections::HashSet;

/// Conditions under which the proposed program touches a byte that the original doesn't touch
/// between the same two calls. It may only write where the original writes.
pub(crate) fn new_accesses(
    values: &mut Values,
    original: &State,
    proposed: &State,
    frames: &[Frame],
) -> Vec<ValueId> {
    let known: HashSet<&Access> = original.accesses.iter().collect();
    let mut conditions = Vec::new();
    for access in proposed.accesses.iter().filter(|access| !known.contains(access)) {
        let width = values.width(access.place.base);
        if frames.iter().any(|frame| frame.has(access.place, width)) {
            continue;
        }
        let others = original
            .accesses
            .iter()
            .filter(|other| other.memory == access.memory && (other.is_write || !access.is_write));
        let others: Vec<&Access> = others.collect();
        let mut is_new = values.bool(false);
        for byte in 0..access.place.size {
            let uncovered = is_uncovered(values, access.place, byte, &others);
            is_new = values.or(is_new, uncovered);
        }
        let when = access.when.unwrap_or_else(|| values.bool(true));
        conditions.push(values.and(when, is_new));
    }
    conditions
}

/// Whether none of these accesses has a byte of a place.
fn is_uncovered(values: &mut Values, place: Place, byte: u32, others: &[&Access]) -> ValueId {
    let address = place.address(values, byte);
    let mut uncovered = values.bool(true);
    for other in others {
        let start = other.place.address(values, 0);
        let distance = values.minus(address, start);
        let size = values.small(values.width(distance), other.place.size.into());
        let mut covers = values.below(distance, size);
        if let Some(when) = other.when {
            covers = values.and(when, covers);
        }
        let misses = values.not(covers);
        uncovered = values.and(uncovered, misses);
    }
    uncovered
}

/// Conditions under which the original touches the address 0.
pub(crate) fn touches_null(values: &mut Values, original: &State) -> Vec<ValueId> {
    let places = original.accesses.iter().map(|access| (access.place, access.when));
    let mut conditions = Vec::new();
    for (place, when) in places {
        let address = place.address(values, 0);
        let zero = values.small(values.width(address), 0);
        let is_null = values.equal(address, zero);
        let when = when.unwrap_or_else(|| values.bool(true));
        conditions.push(values.and(when, is_null));
    }
    conditions
}
