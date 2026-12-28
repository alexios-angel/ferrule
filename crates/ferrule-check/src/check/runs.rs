//! Runs both programs on one input without unknown values.

use super::{Check, Found};
use crate::compare::{Comparison, Problem, Seen, Suspect, What, observe};
use crate::pair::Difference;
use crate::trace;
use ferrule_symbolic::{End, Frame, GaveUp, Place};

/// A run on a concrete input is given up after so many rules, because a loop can take billions of
/// rounds.
const TRY_STEPS: u64 = 200_000;

impl Check<'_, '_, '_> {
    /// Runs both programs on an input, and compares what they do.
    pub(crate) fn try_input(&mut self, index: usize) -> Result<Found, GaveUp> {
        let calls = usize::MAX;
        let mut ends = Vec::new();
        for (side, &program) in self.sides.iter_mut().zip(&self.programs) {
            let input = self.question.input_term(side, index, calls)?;
            let before = self.question.limit_steps(TRY_STEPS);
            let end = self.question.run(side, program, input);
            self.question.end_limit(before);
            ends.push(end?);
        }
        let mut seen = Vec::new();
        for (side, &end) in self.sides.iter().zip(&ends) {
            seen.push(observe(self.question, side, end)?);
        }
        let Some(what) = self.first_difference(index, &seen[0], &seen[1])? else {
            return Ok(None);
        };
        let calls = seen.iter().map(|seen| seen.calls.len()).max().unwrap_or(0);
        self.report(index, calls, what).map(Some)
    }

    /// The first thing that two runs without unknown values did differently.
    fn first_difference(
        &mut self,
        index: usize,
        original: &Seen,
        proposed: &Seen,
    ) -> Result<Option<What>, GaveUp> {
        if !matches!(original.end, End::Returned(_))
            || matches!(proposed.end, End::Open(_) | End::Refused(_))
        {
            return Ok(None);
        }
        let frames = self.known_frames(index);
        let suspects = self.suspects_of_runs(&frames, original, proposed)?;
        let values = &self.question.context.values;
        let is_true = |suspect: &&Suspect| {
            values.as_number(suspect.clearly).is_some_and(|number| number.bit(0))
        };
        let first = suspects.iter().find(is_true);
        Ok(first.map(|suspect| {
            let address = suspect.address.and_then(|address| values.as_number(address));
            address.map_or(suspect.what.clone(), |address| suspect.what.clone().at(address))
        }))
    }

    /// What can differ between two runs without unknown values.
    fn suspects_of_runs(
        &mut self,
        frames: &[Frame],
        original: &Seen,
        proposed: &Seen,
    ) -> Result<Vec<Suspect>, GaveUp> {
        let context = &mut self.question.context;
        let private = context.aliasing.private.take();
        let mut comparison = Comparison {
            values: &mut context.values,
            aliasing: &mut context.aliasing,
            frames,
            suspects: Vec::new(),
        };
        let result = comparison.all(original, proposed);
        let suspects = comparison.suspects;
        context.aliasing.private = private;
        match result {
            Ok(()) => Ok(suspects),
            Err(Problem::GaveUp(why)) => Err(why),
            // Every address is known.
            Err(Problem::Obstacle(_)) => Ok(Vec::new()),
        }
    }

    /// The stack frames for one input.
    fn known_frames(&mut self, index: usize) -> Vec<Frame> {
        let values = &mut self.question.context.values;
        let input = &mut self.question.inputs[index];
        let known = |frame: &Frame| {
            let pointer = frame.pointer.address(values, 0);
            let number = values.evaluate(pointer, input);
            let pointer = values.number(values.width(pointer), &number);
            Frame { pointer: Place::new(values, pointer, 0), end: frame.end }
        };
        self.frames.iter().map(known).collect()
    }

    fn report(
        &mut self,
        index: usize,
        calls: usize,
        what: What,
    ) -> Result<Box<Difference>, GaveUp> {
        let (mut did, mut at) = (Vec::new(), [None, None]);
        let (mut inputs, mut called) = (Vec::new(), Vec::new());
        for (number, side) in self.sides.iter_mut().enumerate() {
            let program = self.programs[number];
            let input = self.question.input_term(side, index, calls)?;
            let end = self.question.run(side, program, input)?;
            did.push(trace::describe(side, end, &what));
            at[number] = trace::find(self.question, side, (program, input), &what);
            inputs.push(input);
            called.push(side.cell(end, "<calls>"));
        }
        let did = did.try_into().expect("there is one for each program");
        Ok(Box::new(Difference { input: inputs[0], what, did, at, calls: called[0] }))
    }
}
