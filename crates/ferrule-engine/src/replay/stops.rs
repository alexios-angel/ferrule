//! The stops of a recording, and the ways between them.

use super::values::{Check, Operand, Origin};
use ferrule_term::TermId;

/// A stop, with the ways that go on from there.
pub(super) struct Stopover {
    pub(super) shape: TermId,
    pub(super) holes: Vec<Hole>,
    /// Where the values in all of its ways come from.
    pub(super) origins: Vec<Origin>,
    pub(super) paths: Vec<Path>,
}

/// What goes into a hole.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Hole {
    Integer,
    Term,
    /// A map, and after it the values that some of its keys have by now.
    Memory(Vec<Entry>),
}

/// A value that isn't in its map yet. So a variable of the program can stay in a register.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) struct Entry {
    /// The hole that holds its key, which is an integer.
    pub(super) key: usize,
    /// Whether the value is an integer, and not a term.
    pub(super) is_integer: bool,
}

impl Stopover {
    /// For each word, whether it is an integer, and not a term. A hole can take several words.
    pub(super) fn integers(&self) -> Vec<bool> {
        let mut integers = Vec::new();
        for hole in &self.holes {
            integers.push(*hole == Hole::Integer);
            if let Hole::Memory(entries) = hole {
                integers.extend(entries.iter().map(|entry| entry.is_integer));
            }
        }
        integers
    }

    /// The first word of each hole.
    pub(super) fn places(&self) -> Vec<usize> {
        let mut next = 0;
        let place = |hole: &Hole| {
            let more = if let Hole::Memory(entries) = hole { entries.len() } else { 0 };
            next += 1 + more;
            next - 1 - more
        };
        self.holes.iter().map(place).collect()
    }
}

/// One way from a stop to the next one.
pub(super) struct Path {
    pub(super) checks: Vec<Check>,
    /// The stop at its end, and what is in the holes of that.
    pub(super) to: usize,
    pub(super) holes: Vec<Operand>,
    pub(super) steps: u64,
    /// How many rules were applied, those of functions included.
    pub(super) applied: u64,
}

impl Path {
    /// Shows each term in it, so that it can be replaced.
    pub(super) fn visit(&mut self, change: &mut dyn FnMut(&mut TermId)) {
        let asked = self.checks.iter_mut().flat_map(|check| check.question.needs_mut());
        visit(asked.chain(&mut self.holes), change);
    }
}

/// Shows each term among some operands, so that it can be replaced.
pub(super) fn visit<'o>(
    operands: impl Iterator<Item = &'o mut Operand>,
    change: &mut dyn FnMut(&mut TermId),
) {
    for operand in operands {
        if let Operand::KnownTerm(term) = operand {
            change(term);
        }
    }
}
