//! What the registers of a recording hold.

use super::values::Constant;
use ferrule_term::{Int, Store, TermId, View};

/// What a register holds: an integer that is computed with, or a word for a term. Two terms are the
/// same if their words are. The other way round, that is only certain if none of them is young.
pub(super) type Word = i64;

/// What a word for a term stands for. The lowest two bits say which of these it is.
#[derive(Clone, Copy)]
pub(super) enum Meaning {
    /// A term in the store. An integer is one only if a word is too short for it.
    Old(TermId),
    Integer(i64),
    /// The value with this number.
    Young(u32),
    /// The map with this number, after so many changes.
    Changed(u32, u32),
}

pub(super) fn meaning(word: Word) -> Meaning {
    // The parts of a word are what `from_meaning` has put there.
    match word & 3 {
        0 => Meaning::Old(TermId((word >> 2) as u32)),
        1 => Meaning::Integer(word >> 2),
        2 => Meaning::Young((word >> 2) as u32),
        _ => Meaning::Changed((word >> 34) as u32, (word >> 2) as u32),
    }
}

pub(super) fn from_meaning(meaning: Meaning) -> Word {
    match meaning {
        Meaning::Old(term) => i64::from(term.0) << 2,
        Meaning::Integer(value) => value << 2 | 1,
        Meaning::Young(value) => i64::from(value) << 2 | 2,
        Meaning::Changed(map, changes) => i64::from(map) << 34 | i64::from(changes) << 2 | 3,
    }
}

/// The word for a term.
#[inline]
pub(super) fn to_word(store: &Store, term: TermId) -> Word {
    match store.view(term) {
        View::Int(Int::Small(value)) if fits(value) => from_meaning(Meaning::Integer(value)),
        _ => from_meaning(Meaning::Old(term)),
    }
}

/// The word for the term of an integer.
#[inline]
pub(super) fn integer_word(store: &mut Store, value: i64) -> Word {
    if fits(value) {
        return from_meaning(Meaning::Integer(value));
    }
    from_meaning(Meaning::Old(store.small_int(value)))
}

fn fits(value: i64) -> bool {
    value << 2 >> 2 == value
}

/// The term that a word stands for, if it isn't young.
pub(super) fn to_term(store: &mut Store, word: Word) -> TermId {
    old(store, word).expect("the young ones have grown up")
}

pub(super) fn old(store: &mut Store, word: Word) -> Option<TermId> {
    match meaning(word) {
        Meaning::Old(term) => Some(term),
        Meaning::Integer(value) => Some(store.small_int(value)),
        _ => None,
    }
}

/// The integer that a word for a term stands for, if it is a small one.
#[inline]
pub(super) fn to_integer(store: &Store, word: Word) -> Option<i64> {
    match meaning(word) {
        Meaning::Integer(value) => Some(value),
        Meaning::Old(term) => match store.view(term) {
            View::Int(Int::Small(value)) => Some(value),
            _ => None,
        },
        _ => None,
    }
}

/// What kind of constant a word for a term stands for. The young terms are none.
#[inline]
pub(super) fn constant(store: &Store, word: Word) -> Option<Constant> {
    match meaning(word) {
        Meaning::Integer(_) => Some(Constant::Integer),
        Meaning::Old(term) => Constant::of(store, term),
        _ => None,
    }
}

/// The integer or the term that is in a register.
pub(super) fn from_word(store: &mut Store, word: Word, is_integer: bool) -> TermId {
    if is_integer { store.small_int(word) } else { to_term(store, word) }
}
