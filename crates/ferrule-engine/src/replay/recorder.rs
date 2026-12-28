//! Makes one recording, from a stop to the next one.

use super::known::Known;
use super::record::Recording;
use super::shape::in_holes;
use super::stops::{Hole, Path};
use super::values::Operand;
use super::{LONGEST, MOST_HOLES, Replay};
use crate::engine::Engine;
use crate::machine::Machine;
use crate::run::{Limit, Limits, Stop};
use crate::unknowns::{Partial, Pause};
use ferrule_term::{SortId, TermId};
use hashbrown::{HashMap, HashSet};
use std::rc::Rc;

/// One recording while it is made.
pub(super) struct Recorder<'r> {
    engine: &'r Engine,
    known: &'r mut Known,
    int: SortId,
    stop: usize,
    recording: Recording<'r>,
    configuration: TermId,
    /// The shapes that it has passed.
    own: HashSet<TermId>,
    /// The shapes without the rest of each continuation, and what these rests were.
    rests: HashMap<TermId, Vec<TermId>>,
    pub(super) steps: u64,
    applied: u64,
}

impl<'r> Recorder<'r> {
    pub(super) fn new<'a: 'r>(replay: &'r mut Replay<'a>, stop: usize) -> Recorder<'r> {
        let (engine, known, int) = (replay.engine, &mut replay.known, replay.int);
        let configuration = known.unknown_configuration(stop);
        let (now, text) = (known.now(stop), Rc::clone(&known.text));
        let own = &known.stops[stop];
        let mut recording =
            Recording::new(engine.definition(), int, text, own.origins.clone(), now);
        recording.earlier = own.paths.iter().map(|path| path.checks.clone()).collect();
        let configuration = recording.remember(&mut known.store, configuration, own);
        let (own, rests) = (HashSet::new(), HashMap::new());
        let (steps, applied) = (0, 0);
        Recorder { engine, known, int, stop, recording, configuration, own, rests, steps, applied }
    }

    /// Goes to the next stop. None if there is none in the next `most` steps, or if something can't
    /// be recorded.
    pub(super) fn path(&mut self, machine: &mut Machine, most: u64) -> Result<Option<Path>, Stop> {
        loop {
            let store = &mut self.known.store;
            let closed = self.known.shapes.closed(store, self.configuration);
            let open = self.known.shapes.open(store, self.configuration);
            let (Some(closed), Some(open)) = (closed, open) else { return Ok(None) };
            let rests = self.known.shapes.rests(store, self.configuration);
            if let Some(shape) = self.next_stop(closed, open, &rests) {
                return Ok(self.end(shape));
            }
            self.own.insert(closed);
            self.rests.insert(open, rests);
            if self.steps > 0 {
                self.known.passed.insert(closed);
            }
            if self.steps == most || !self.step(machine)? {
                return Ok(None);
            }
        }
    }

    /// The shape in which the recording can end here, if it can.
    fn next_stop(&self, closed: TermId, open: TermId, rests: &[TermId]) -> Option<TermId> {
        // Up to the first check with a new answer, the way has to be the old one.
        if self.steps == 0 || self.recording.is_known_way() {
            return None;
        }
        let stops = &self.known.by_shape;
        // Two ways may also have come together again.
        let meets =
            !self.known.stops[self.stop].paths.is_empty() && self.known.passed.contains(&closed);
        if meets || self.own.contains(&closed) || stops.contains_key(&closed) {
            return Some(closed);
        }
        (self.is_next_round(open, rests) || stops.contains_key(&open)).then_some(open)
    }

    /// Whether everything that was to be done after an earlier configuration of this shape is still
    /// to be done after this one.
    fn is_next_round(&self, open: TermId, rests: &[TermId]) -> bool {
        let Known { shapes, store, .. } = &*self.known;
        self.rests.get(&open).is_some_and(|old| shapes.all_end_with(store, rests, old))
    }

    fn end(&mut self, shape: TermId) -> Option<Path> {
        let known = &mut *self.known;
        let mut kinds = known.holes(self.int, shape);
        let holes = in_holes(&known.store, self.configuration, shape, MOST_HOLES)?;
        let holes = holes.into_iter().zip(&kinds).map(|(hole, kind)| {
            self.recording.operand(&mut known.store, hole, *kind == Hole::Integer)
        });
        let holes = holes.collect::<Option<Vec<Operand>>>()?;
        let words = self.recording.keep_entries(&mut known.store, &holes, &mut kinds)?;
        known.stops[self.stop].origins = std::mem::take(&mut self.recording.origins);
        let to = known.stop(Some(self.stop), shape, kinds, &words);
        Some(Path {
            checks: std::mem::take(&mut self.recording.checks),
            to,
            holes: words,
            steps: self.steps,
            applied: self.applied,
        })
    }

    /// Applies one rule. False if that can't be recorded.
    fn step(&mut self, machine: &mut Machine) -> Result<bool, Stop> {
        let limits = Limits { steps: LONGEST, ..machine.limits() };
        loop {
            let (engine, store) = (self.engine, &mut self.known.store);
            let interrupted = &mut *machine.interrupted;
            let unknowns = &mut self.recording;
            let other = Machine::new(engine, &engine.code, store, limits, interrupted);
            let done = other.with_unknowns(unknowns).explore(self.configuration, 1);
            match done {
                Ok(Partial { term, pause: Pause::Depth, applied, .. }) => {
                    self.configuration = term;
                    self.steps += 1;
                    self.applied += applied;
                    return Ok(true);
                }
                Ok(Partial { pause: Pause::Depends(term), .. }) => {
                    let fixed = self.recording.look_at(store, self.configuration, term);
                    let Some(fixed) = fixed else { return Ok(false) };
                    self.configuration = fixed;
                }
                Err(stop @ (Stop::Interrupted | Stop::Limit(Limit::Time))) => return Err(stop),
                // The machine gets to the same place, and finds the reason once more.
                _ => return Ok(false),
            }
        }
    }
}
