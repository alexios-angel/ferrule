//! Whether two addresses can be the same.
//!
//! Nothing is assumed. If it isn't known, the run stops with a condition that decides it.

use super::Place;
use crate::op::{Op, wrap};
use crate::value::{ValueId, Values};
use std::collections::{HashMap, HashSet};

/// The part of the stack that belongs to a function: everything below the stack pointer that it has
/// got, and so many bytes from there on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Frame {
    /// The stack pointer at the start.
    pub pointer: Place,
    /// How many bytes from there on belong to the function as well.
    pub end: u64,
}

impl Frame {
    /// Whether a place is certainly inside. An address with an unknown distance to the stack
    /// pointer isn't.
    pub fn has(self, place: Place, width: u32) -> bool {
        let distance = self.pointer.distance(place, width);
        let is_below = distance >> (width.min(64) - 1) & 1 == 1;
        place.base == self.pointer.base && (is_below || distance < self.end)
    }
}

/// Why something can't be read or written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Obstacle {
    /// This condition has to be decided first.
    Depends(ValueId),
    /// Nothing was ever written there.
    Empty,
    /// It isn't known whether two places meet, and nothing can be asked to find out.
    Unclear,
}

/// What is known about addresses in the current run.
#[derive(Default)]
pub struct Aliasing {
    /// Conditions that were decided, and how.
    pub facts: HashMap<ValueId, bool>,
    /// The function's own stack frame, if nothing else can point into it.
    pub private: Option<Frame>,
    /// Whether the memory that is looked at has forgotten that, as [`Memory::is_shared`] says.
    pub(super) is_shared: bool,
    /// The conditions that this module has asked for.
    pub asked: HashSet<ValueId>,
}

impl Aliasing {
    /// Whether a condition is known to hold.
    pub fn decided(&self, values: &Values, condition: ValueId) -> Option<bool> {
        let number = values.as_number(condition).map(|number| number.bit(0));
        number.or_else(|| self.facts.get(&condition).copied())
    }

    /// A place seen from the base of another one. `None` if the two don't meet.
    pub(super) fn seen_from(
        &mut self,
        values: &mut Values,
        place: Place,
        other: Place,
    ) -> Result<Option<Place>, Obstacle> {
        if place.base == other.base {
            return Ok(Some(place));
        }
        if self.is_private(values, place, other) || self.is_private(values, other, place) {
            return Ok(None);
        }
        let is_first = place.base < other.base;
        let (a, b) = if is_first { (place, other) } else { (other, place) };
        let Some(by) = self.distance(values, a, b)? else { return Ok(None) };
        let by = if is_first { by } else { -by };
        Ok(Some(Place { base: other.base, offset: other.moved(values, by), size: place.size }))
    }

    /// Whether one place is in the private stack frame, and the other has nothing to do with the
    /// stack pointer.
    fn is_private(&self, values: &Values, place: Place, other: Place) -> bool {
        self.private.filter(|_| !self.is_shared).is_some_and(|frame| {
            frame.has(place, values.width(place.base))
                && !values.share_unknowns(other.base, frame.pointer.base)
        })
    }

    /// Makes sure that no two of these places meet.
    pub(super) fn check_apart(
        &mut self,
        values: &mut Values,
        places: &[(Place, bool)],
    ) -> Result<(), Obstacle> {
        let pairs = places.iter().enumerate().flat_map(|(index, &(place, _))| {
            places[..index].iter().map(move |&(earlier, _)| (place, earlier))
        });
        for (place, earlier) in pairs {
            let seen = self.seen_from(values, place, earlier)?;
            if seen.is_some_and(|seen| seen.common(earlier, values.width(earlier.base)).is_some()) {
                return Err(Obstacle::Unclear);
            }
        }
        Ok(())
    }

    /// How far `a` starts behind `b`. `None` if they don't meet.
    fn distance(
        &mut self,
        values: &mut Values,
        a: Place,
        b: Place,
    ) -> Result<Option<i64>, Obstacle> {
        let (start_a, start_b) = (a.address(values, 0), b.address(values, 0));
        let distance = values.minus(start_a, start_b);
        let apart = values.are_apart(distance, a.size, b.size);
        self.asked.insert(apart);
        match self.decided(values, apart) {
            Some(true) => return Ok(None),
            Some(false) => {}
            None => return Err(Obstacle::Depends(apart)),
        }
        // The most likely distance first.
        let ahead = (1..i64::from(a.size)).map(|by| -by);
        for by in (0..i64::from(b.size)).chain(ahead) {
            let width = values.width(distance);
            let number = values.number(width, &wrap(&by.into(), width));
            let same = values.equal(distance, number);
            self.asked.insert(same);
            match self.decided(values, same) {
                Some(false) => {}
                Some(true) => return Ok(Some(by)),
                None => return Err(Obstacle::Depends(same)),
            }
        }
        Err(Obstacle::Unclear)
    }
}

impl Values {
    /// Whether two pieces of memory don't meet, if the first starts `distance` behind the second.
    fn are_apart(&mut self, distance: ValueId, size: u32, other: u32) -> ValueId {
        let width = self.width(distance);
        let (size, other) = (self.small(width, size.into()), self.small(width, other.into()));
        let zero = self.small(width, 0);
        let ahead = self.minus(zero, distance);
        let meets_behind = self.apply(Op::Ult, 1, &[distance, other]);
        let meets_ahead = self.apply(Op::Ult, 1, &[ahead, size]);
        let meets = self.or(meets_behind, meets_ahead);
        self.not(meets)
    }
}
