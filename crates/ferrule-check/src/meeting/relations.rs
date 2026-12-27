//! What the values of the samples have to do with each other.

use super::{Learner, Sample, Seen, is_of_frame};
use ferrule_symbolic::{GaveUp, Possible, ValueId};
use num_bigint::BigInt;

/// Finding out what is known about the values.
impl Learner<'_, '_, '_> {
    /// Whether a condition holds for every input that gets to a sample.
    pub(super) fn always(&mut self, sample: usize, condition: ValueId) -> Result<bool, GaveUp> {
        let values = &mut self.question.context.values;
        if let Some(number) = values.as_number(condition) {
            return Ok(number.bit(0));
        }
        let Sample { joint, known, .. } = &mut self.samples[sample];
        let state = &joint.proposed;
        if let Some(&holds) = known.get(&condition).or_else(|| state.facts.get(&condition)) {
            return Ok(holds);
        }
        let mut path = state.path.clone();
        path.push(values.not(condition));
        let holds = match self.question.possible(&path, &state.witnesses) {
            Possible::No => true,
            Possible::Yes(_) => false,
            Possible::Maybe(why) if why.timed_out => return Err(why),
            Possible::Maybe(_) => false,
        };
        known.insert(condition, holds);
        Ok(holds)
    }

    /// Whether two values are the same in every sample.
    fn agree(&mut self, a: &[ValueId], b: &[ValueId]) -> Result<bool, GaveUp> {
        for (sample, (&a, &b)) in a.iter().zip(b).enumerate() {
            let same = self.question.context.values.equal(a, b);
            if !self.always(sample, same)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// A value that is right for every sample, if the unknown ones in it have the right value.
    pub(super) fn explain(&mut self, seen: &Seen) -> Result<ValueId, GaveUp> {
        let values = &self.question.context.values;
        if values.mentions(seen[0], &self.tag) {
            return Err(GaveUp::because("a loop is entered from its own inside"));
        }
        let was_of_frame = seen.iter().any(|&value| is_of_frame(values, self.frames, value));
        let value = self.explanation(seen)?;
        // An address in the stack frame has to stay one that is known to be there.
        if was_of_frame && !is_of_frame(&self.question.context.values, self.frames, value) {
            return Err(GaveUp::because(
                "it isn't known how an address in the stack frame changes in a loop",
            ));
        }
        Ok(value)
    }

    fn explanation(&mut self, seen: &Seen) -> Result<ValueId, GaveUp> {
        if self.agree(&vec![seen[0]; seen.len()], seen)? {
            return Ok(seen[0]);
        }
        for index in self.likely(seen) {
            if let Some(value) = self.by_other(seen, index)? {
                return Ok(value);
            }
        }
        let width = self.width(seen);
        for index in 0..self.unknowns.len() {
            let (low, own) = self.unknowns[index].clone();
            let bits = self.width(&own);
            if !(8..width).contains(&bits) {
                continue;
            }
            let lowest = self.parts(seen, 0, bits);
            if self.agree(&lowest, &own)? {
                let high = self.parts(seen, bits, width - bits);
                let high = self.explain(&high)?;
                return Ok(self.question.context.values.join(&[high, low]));
            }
        }
        let name = format!("h{}{}", self.tag, self.unknowns.len());
        let unknown = self.question.context.values.input(&name, width);
        self.unknowns.push((unknown, seen.clone()));
        Ok(unknown)
    }

    fn parts(&mut self, seen: &Seen, low: u32, width: u32) -> Seen {
        let values = &mut self.question.context.values;
        seen.iter().map(|&value| values.part(value, low, width)).collect()
    }

    /// The unknown values that can explain another one. Those that a hint names come first.
    pub(super) fn likely(&mut self, seen: &Seen) -> Vec<usize> {
        let mut named = Vec::new();
        for [original, proposed] in self.hinted.clone() {
            let width = self.width(&original);
            if width <= self.width(seen) && self.parts(seen, 0, width) == original {
                named.push(proposed);
            }
        }
        let mut all: Vec<usize> = (0..self.unknowns.len()).collect();
        all.sort_by_key(|&index| !named.contains(&self.unknowns[index].1));
        all
    }

    /// The value as `first + factor * (unknown - its first value)`.
    pub(super) fn by_other(
        &mut self,
        seen: &Seen,
        index: usize,
    ) -> Result<Option<ValueId>, GaveUp> {
        let (unknown, own) = self.unknowns[index].clone();
        let (from, width) = (self.width(&own), self.width(seen));
        for all in self.widened(&[&[unknown][..], &own].concat(), width) {
            let Some((factor, is_measured)) = self.factor(seen, &all[1..]) else { continue };
            let all = self.line(seen[0], factor, &all);
            // Without a measure, a small value such as a flag could look like the reason for a
            // large one just by chance.
            if all[1..] == *seen || (is_measured || from == width) && self.agree(&all[1..], seen)? {
                return Ok(Some(all[0]));
            }
        }
        Ok(None)
    }

    /// `first + factor * (value - its first value)` for each value. The first of them is the
    /// unknown one, and the others are what it is in the samples.
    fn line(&mut self, first: ValueId, factor: ValueId, all: &[ValueId]) -> Seen {
        let values = &mut self.question.context.values;
        let mut line = |value| {
            let distance = values.minus(value, all[1]);
            let distance = values.times(factor, distance);
            values.plus(first, distance)
        };
        all.iter().map(|&value| line(value)).collect()
    }

    /// The values with more bits, in both ways to get those. None, if they have too many already.
    pub(super) fn widened(&mut self, all: &[ValueId], width: u32) -> Vec<Seen> {
        let values = &mut self.question.context.values;
        let from = values.width(all[0]);
        if from >= width {
            return if from == width { vec![all.to_vec()] } else { Vec::new() };
        }
        let without_sign = all.iter().map(|&value| values.resize(value, width)).collect();
        let with_sign = all.iter().map(|&value| values.resize_signed(value, width)).collect();
        vec![without_sign, with_sign]
    }

    /// How much faster than another value this one grows, by the first samples in which both have
    /// changed by a number. `None` if only this one changes. If there are no such samples, it is 1,
    /// and the result says that this isn't measured.
    fn factor(&mut self, seen: &[ValueId], other: &[ValueId]) -> Option<(ValueId, bool)> {
        let values = &mut self.question.context.values;
        let width = values.width(seen[0]);
        for (&value, &other_value) in seen.iter().zip(other).skip(1) {
            let by = values.minus(value, seen[0]);
            let other_by = values.minus(other_value, other[0]);
            let (Some(by), Some(other_by)) = (values.signed(by), values.signed(other_by)) else {
                continue;
            };
            if other_by != BigInt::ZERO {
                let is_whole = (&by % &other_by) == BigInt::ZERO;
                return is_whole.then(|| (values.signed_number(width, &(by / other_by)), true));
            }
            if by != BigInt::ZERO {
                return None;
            }
        }
        Some((values.small(width, 1), false))
    }
}
