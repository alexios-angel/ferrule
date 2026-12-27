//! Memory with unknown bytes, some of them at unknown addresses.
//!
//! A memory is a list of chunks on top of what was there at the start. No two chunks overlap. If a
//! new address may or may not meet a chunk, the run stops with the condition that decides it, and
//! goes on once for each case.

use crate::op::{Op, wrap};
use crate::value::{ValueId, Values};
use num_bigint::BigUint;
use std::collections::HashMap;
use std::sync::Arc;

/// What is where nothing was written.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Start {
    /// Nothing that can be read.
    Nothing,
    /// The same byte everywhere.
    Filled(u8),
    /// The bytes of an input.
    Input(Arc<str>),
}

/// Bytes next to each other. An address is a sum of unknown values, the base, and a number.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Place {
    /// The part of the address that isn't known.
    pub base: ValueId,
    /// How many bytes it is from there.
    pub offset: u64,
    /// In bytes.
    pub size: u32,
}

/// Bytes that were written.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Chunk {
    /// Where they are.
    pub place: Place,
    /// What they are.
    pub value: ValueId,
    /// Whether the first byte is the most significant one.
    pub big: bool,
}

/// What is known about a memory.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Memory {
    /// What it was before anything was written.
    pub start: Start,
    /// In order of their places, so that equal memories look the same.
    pub chunks: Vec<Chunk>,
    /// A called function has got an address in the stack frame, so that any other address can
    /// point there as well from now on.
    pub is_shared: bool,
}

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
    is_shared: bool,
    /// The conditions that this module has asked for.
    pub asked: std::collections::HashSet<ValueId>,
}

impl Place {
    /// The bytes at an address.
    pub fn new(values: &mut Values, address: ValueId, size: u32) -> Place {
        let polynomial = Arc::clone(values.polynomial(address));
        let Some(offset) = polynomial.terms.get(&Vec::new()) else {
            return Place { base: address, offset: 0, size };
        };
        let mut base = crate::form::Polynomial::clone(&polynomial);
        base.terms.remove(&Vec::new());
        let offset = u64::try_from(offset).expect("an address has at most 64 bits");
        Place { base: values.build(&base), offset, size }
    }

    /// The address of one of the bytes.
    pub fn address(self, values: &mut Values, more: u32) -> ValueId {
        let width = values.width(self.base);
        let offset = values.number(width, &(BigUint::from(self.offset) + more));
        values.plus(self.base, offset)
    }

    /// The offset so many bytes further on.
    fn moved(self, values: &Values, by: i64) -> u64 {
        let width = values.width(self.base);
        let offset = self.offset.wrapping_add_signed(by);
        if width >= 64 { offset } else { offset & ((1 << width) - 1) }
    }

    /// How far behind this place another one starts. After the last address comes the first.
    fn distance(self, other: Place, width: u32) -> u64 {
        let distance = other.offset.wrapping_sub(self.offset);
        if width >= 64 { distance } else { distance & ((1 << width) - 1) }
    }

    /// Which bytes of this place the other one has, for two places with the same base: the first
    /// one, and which byte of the other one that is, and how many.
    fn common(self, other: Place, width: u32) -> Option<(u32, u32, u32)> {
        let ahead = self.distance(other, width);
        if ahead < u64::from(self.size) {
            let first = u32::try_from(ahead).expect("it is less than the size");
            return Some((first, 0, other.size.min(self.size - first)));
        }
        let behind = other.distance(self, width);
        (behind < u64::from(other.size)).then(|| {
            let first = u32::try_from(behind).expect("it is less than the size");
            (0, first, self.size.min(other.size - first))
        })
    }
}

impl Aliasing {
    /// Whether a condition is known to hold.
    pub fn decided(&self, values: &Values, condition: ValueId) -> Option<bool> {
        let number = values.as_number(condition).map(|number| number.bit(0));
        number.or_else(|| self.facts.get(&condition).copied())
    }

    /// A place seen from the base of another one. `None` if the two don't meet.
    fn seen_from(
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
    fn check_apart(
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

/// Some bytes that were found for a place: the first one that they are there, how many, and their
/// value.
type Piece = (u32, u32, ValueId);

impl Chunk {
    /// Finds the bytes that a place, seen from the base of this chunk, has in common with it.
    fn add_pieces(&self, values: &mut Values, place: Place, big: bool, found: &mut Vec<Piece>) {
        let common = place.common(self.place, values.width(place.base));
        let Some((first, from, count)) = common else { return };
        if self.big == big {
            found.push((first, count, self.bytes(values, from, count)));
            return;
        }
        for byte in 0..count {
            found.push((first + byte, 1, self.bytes(values, from + byte, 1)));
        }
    }

    /// Some bytes of the chunk, by their addresses.
    fn bytes(self, values: &mut Values, first: u32, count: u32) -> ValueId {
        let low = if self.big { self.place.size - first - count } else { first };
        values.part(self.value, 8 * low, 8 * count)
    }

    fn cut(self, values: &mut Values, first: u32, count: u32) -> Chunk {
        let offset = self.place.moved(values, first.into());
        let place = Place { offset, size: count, ..self.place };
        Chunk { place, value: self.bytes(values, first, count), big: self.big }
    }
}

impl Memory {
    /// A memory in which nothing was written yet.
    pub fn new(start: Start) -> Memory {
        Memory { start, chunks: Vec::new(), is_shared: false }
    }

    /// Takes over what a call can't have changed in the memory before it.
    pub fn exchange(
        &mut self,
        old: &Memory,
        values: &mut Values,
        aliasing: &mut Aliasing,
        mut given: Vec<ValueId>,
    ) -> Result<(), Obstacle> {
        let Some(frame) = aliasing.private.filter(|_| !old.is_shared) else {
            self.is_shared = old.is_shared;
            return Ok(());
        };
        let is_own = |values: &Values, place| frame.has(place, values.width(place.base));
        for chunk in old.chunks.iter().filter(|chunk| !is_own(values, chunk.place)) {
            given.extend([chunk.value, chunk.place.base]);
        }
        self.is_shared =
            given.iter().any(|&value| values.share_unknowns(value, frame.pointer.base));
        if !self.is_shared {
            self.chunks = old.chunks.clone();
            self.chunks.retain(|chunk| is_own(values, chunk.place));
            self.keep_callers_part(old, values, aliasing, frame)?;
        }
        Ok(())
    }

    /// What the caller has put into a frame, such as the address to return to, stays as well.
    fn keep_callers_part(
        &mut self,
        old: &Memory,
        values: &mut Values,
        aliasing: &mut Aliasing,
        frame: Frame,
    ) -> Result<(), Obstacle> {
        let width = values.width(frame.pointer.base);
        for offset in 0..frame.end {
            let offset = frame.pointer.offset.wrapping_add(offset);
            let place = Place { offset, size: 1, ..frame.pointer };
            let is_there = |chunk: &Chunk| {
                chunk.place.base == place.base && chunk.place.common(place, width).is_some()
            };
            if !self.chunks.iter().any(is_there) {
                let value = old.load(values, aliasing, place, false)?;
                self.chunks.push(Chunk { place, value, big: false });
            }
        }
        self.chunks.sort_unstable();
        Ok(())
    }

    /// The bytes at a place, as one number.
    pub fn load(
        &self,
        values: &mut Values,
        aliasing: &mut Aliasing,
        place: Place,
        big: bool,
    ) -> Result<ValueId, Obstacle> {
        aliasing.is_shared = self.is_shared;
        let mut found = Vec::new();
        for chunk in &self.chunks {
            if chunk.place == place && chunk.big == big {
                return Ok(chunk.value);
            }
            if let Some(place) = aliasing.seen_from(values, place, chunk.place)? {
                chunk.add_pieces(values, place, big, &mut found);
            }
        }
        found.sort_unstable();
        let mut parts = Vec::new();
        let mut at = 0;
        for (first, count, value) in found.into_iter().chain([(place.size, 0, place.base)]) {
            if first < at {
                // Chunks are apart, so no input gets here.
                return Err(Obstacle::Unclear);
            }
            for byte in at..first {
                parts.push(self.at_start(values, place, byte)?);
            }
            if count > 0 {
                parts.push(value);
            }
            at = first + count;
        }
        if !big {
            parts.reverse();
        }
        Ok(values.join(&parts))
    }

    /// Whether nothing was written, and nothing can be read either.
    pub fn is_nothing(&self) -> bool {
        self.start == Start::Nothing && self.chunks.is_empty()
    }

    /// The memory after one value was put in the place of another. `None` if that lets two chunks
    /// overlap, because then it isn't known which was written last.
    pub fn replace(
        &self,
        values: &mut Values,
        old: ValueId,
        new: ValueId,
        done: &mut HashMap<ValueId, ValueId>,
    ) -> Option<Memory> {
        let mut chunks: Vec<Chunk> = Vec::new();
        for chunk in &self.chunks {
            let address = chunk.place.address(values, 0);
            let address = values.replace(address, old, new, done);
            let place = Place::new(values, address, chunk.place.size);
            let width = values.width(place.base);
            let meets = |other: &Chunk| {
                other.place.base == place.base && other.place.common(place, width).is_some()
            };
            if chunks.iter().any(meets) {
                return None;
            }
            let value = values.replace(chunk.value, old, new, done);
            chunks.push(Chunk { place, value, big: chunk.big });
        }
        chunks.sort_unstable();
        Some(Memory { chunks, ..self.clone() })
    }

    fn at_start(&self, values: &mut Values, place: Place, byte: u32) -> Result<ValueId, Obstacle> {
        match &self.start {
            Start::Nothing => Err(Obstacle::Empty),
            &Start::Filled(byte) => Ok(values.small(8, byte.into())),
            Start::Input(name) => {
                let address = place.address(values, byte);
                Ok(values.byte(name, address))
            }
        }
    }

    /// The memory after a value was written.
    pub fn store(
        &self,
        values: &mut Values,
        aliasing: &mut Aliasing,
        mut chunk: Chunk,
    ) -> Result<Memory, Obstacle> {
        aliasing.is_shared = self.is_shared;
        let mut chunks = Vec::with_capacity(self.chunks.len() + 1);
        for &old in &self.chunks {
            let place = aliasing.seen_from(values, chunk.place, old.place)?;
            let width = values.width(old.place.base);
            let common = place.and_then(|place| old.place.common(place, width));
            let (Some(place), Some((first, _, count))) = (place, common) else {
                chunks.push(old);
                continue;
            };
            // So that what is left of the old chunk is known to be apart from the new one.
            chunk.place = place;
            if first > 0 {
                chunks.push(old.cut(values, 0, first));
            }
            let end = first + count;
            if end < old.place.size {
                chunks.push(old.cut(values, end, old.place.size - end));
            }
        }
        chunks.push(chunk);
        chunks.sort_unstable();
        Ok(Memory { chunks, ..self.clone() })
    }

    /// One memory for two cases. What was only written in one of them and can't be read in the
    /// other can't be read afterwards either.
    pub fn merge(
        &self,
        other: &Memory,
        values: &mut Values,
        aliasing: &mut Aliasing,
        condition: ValueId,
    ) -> Result<Memory, Obstacle> {
        if self.start != other.start || self.is_shared != other.is_shared {
            return Err(Obstacle::Unclear);
        }
        let mut chunks = Vec::new();
        aliasing.is_shared = self.is_shared;
        let places = self.places_with(other, values);
        aliasing.check_apart(values, &places)?;
        for (place, big) in places {
            let sides = [self, other].map(|memory| memory.load(values, aliasing, place, big));
            match sides {
                [Ok(a), Ok(b)] => {
                    chunks.push(Chunk { place, value: values.if_else(condition, a, b), big });
                }
                [Err(Obstacle::Empty), _] | [_, Err(Obstacle::Empty)] => {}
                [Err(obstacle), _] | [_, Err(obstacle)] => return Err(obstacle),
            }
        }
        chunks.sort_unstable();
        Ok(Memory { chunks, ..self.clone() })
    }

    /// The places that either memory has written, with those put together that overlap.
    pub fn places_with(&self, other: &Memory, values: &Values) -> Vec<(Place, bool)> {
        let chunks = self.chunks.iter().chain(&other.chunks);
        put_together(chunks.map(|chunk| (chunk.place, chunk.big)), values)
    }
}

/// Places, with those made one that overlap. The flag is that of a [`Chunk`].
pub fn put_together(
    places: impl Iterator<Item = (Place, bool)>,
    values: &Values,
) -> Vec<(Place, bool)> {
    let mut all: Vec<(Place, bool)> = Vec::new();
    for (mut place, big) in places {
        let width = values.width(place.base);
        // A place that grows can meet others that it didn't meet before.
        while let Some(at) = all
            .iter()
            .position(|(old, _)| old.base == place.base && old.common(place, width).is_some())
        {
            let (old, _) = all.swap_remove(at);
            place = around(old, place, width);
        }
        all.push((place, big));
    }
    all.sort_unstable();
    all
}

/// The smallest place that has both of two places that overlap.
fn around(a: Place, b: Place, width: u32) -> Place {
    let ahead = a.distance(b, width);
    let (first, second, ahead) =
        if ahead < u64::from(a.size) { (a, b, ahead) } else { (b, a, b.distance(a, width)) };
    let end = u32::try_from(ahead).expect("they overlap") + second.size;
    Place { size: first.size.max(end), ..first }
}
