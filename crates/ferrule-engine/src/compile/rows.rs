//! What is known about each rule while a decision tree is compiled.
//!
//! A row stands for a rule that may still fit. It lists the checks that are still open, and where
//! the parts of the left side were found.

use crate::code::{Register, Shape};
use ferrule_term::{SortId, SymbolId, TermId};
use std::collections::BTreeSet;

/// Where a part of the left side is once a rule fits.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum Source {
    Register(Register),
    /// What a pattern left of a list.
    Middle(Register, Shape),
    /// A map or a set without the keys in these registers.
    Without(Register, Vec<Register>),
}

/// The parts of a left side that were found, variables above all.
pub(super) type Found = Vec<(TermId, Source)>;

/// A rule that may still fit.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Row {
    /// Its place among the rules of the tree.
    pub(super) rule: usize,
    pub(super) open: Vec<Check>,
    pub(super) found: Found,
}

/// Something that still has to hold.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum Check {
    /// The term in a register fits a pattern.
    Pattern(Register, TermId),
    /// The term in a register belongs to a sort, or doesn't. A side condition asks for that.
    Sort(Register, SortId, bool),
    /// Two registers hold the same term, or two different ones.
    Same(Register, Register, bool),
    Entries(Entries),
}

/// A map or a set has these entries, besides those that were `taken` already.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Entries {
    pub(super) map: Register,
    pub(super) entries: Vec<Entry>,
    /// The variable for everything else. If there is none, nothing else may be in it.
    pub(super) rest: Option<TermId>,
    pub(super) taken: Vec<Register>,
}

/// The pattern of an entry. An item of a set has no value.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Entry {
    pub(super) key: TermId,
    pub(super) value: Option<TermId>,
    /// The sorts of the key and the value.
    pub(super) sorts: (SortId, SortId),
}

/// What a decision found out about the term in a register, which always comes first.
#[derive(Clone, Copy)]
pub(super) enum Fact<'t> {
    /// The arguments of the symbol are in the registers from the last one on.
    IsSymbol(Register, SymbolId, Register),
    IsNoneOf(Register, &'t BTreeSet<SymbolId>),
    IsValue(Register, TermId),
    IsNoValueOf(Register, &'t BTreeSet<TermId>),
    HasSort(Register, SortId, bool),
    /// The items are in the registers from the last one on.
    HasItems(Register, Shape, Register),
    LacksItems(Register, Shape),
    AreSame(Register, Register, bool),
    /// The key is in one register, and the value in the next.
    HasKey(Register, Register, Register),
    LacksKey(Register, Register),
    HasSize(Register, u32, bool),
}

impl Row {
    /// How many registers there are up to the last one that this row still needs.
    pub(super) fn registers(&self) -> u32 {
        let open = self.open.iter().map(|check| match check {
            Check::Pattern(term, _) | Check::Sort(term, ..) => *term,
            Check::Same(a, b, _) => *a.max(b),
            Check::Entries(Entries { map, taken, .. }) => last(*map, taken),
        });
        let found = self.found.iter().map(|(_, source)| match source {
            Source::Register(register) | Source::Middle(register, _) => *register,
            Source::Without(map, taken) => last(*map, taken),
        });
        open.chain(found).map(|register| register + 1).max().unwrap_or(0)
    }
}

/// The last of some registers.
fn last(first: Register, others: &[Register]) -> Register {
    others.iter().copied().fold(first, Register::max)
}

impl Check {
    /// Whether one decision tells something about both checks.
    pub(super) fn is_like(&self, other: &Check) -> bool {
        match (self, other) {
            (
                Check::Pattern(a, _) | Check::Sort(a, ..),
                Check::Pattern(b, _) | Check::Sort(b, ..),
            ) => a == b,
            (Check::Same(a, b, _), Check::Same(c, d, _)) => (a, b) == (c, d),
            (Check::Entries(a), Check::Entries(b)) => a.map == b.map,
            _ => false,
        }
    }

    /// Whether a fact can change this check.
    pub(super) fn is_about(&self, fact: Fact) -> bool {
        match (self, fact) {
            (
                Check::Pattern(term, _) | Check::Sort(term, ..),
                Fact::IsSymbol(place, ..)
                | Fact::IsNoneOf(place, _)
                | Fact::IsValue(place, _)
                | Fact::IsNoValueOf(place, _)
                | Fact::HasSort(place, ..)
                | Fact::HasItems(place, ..)
                | Fact::LacksItems(place, _),
            ) => *term == place,
            (Check::Same(a, b, _), Fact::AreSame(c, d, _)) => (*a, *b) == (c, d),
            (
                Check::Entries(entries),
                Fact::HasKey(place, ..) | Fact::LacksKey(place, _) | Fact::HasSize(place, ..),
            ) => entries.map == place,
            _ => false,
        }
    }
}

/// The register that holds a part of the left side, if it was found.
pub(super) fn register_of(row: &Row, part: TermId) -> Option<Register> {
    row.found.iter().find_map(|(known, source)| match source {
        Source::Register(register) if *known == part => Some(*register),
        _ => None,
    })
}
