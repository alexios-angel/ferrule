//! Goes through steps again that differ from earlier ones only in their integers and strings.
//!
//! A loop applies the same rules in every round, to configurations that have the same shape. So the
//! steps of one round are recorded: they are done once more with integers that aren't known. What
//! the rules want to know about them becomes a check, and what they compute becomes an operation.
//! From then on, a round is only these checks and operations. If a check has another answer than
//! before, the way from there on is recorded as well.
//!
//! What a program does after the loop isn't known either, until a rule looks at it. That is how a
//! round can leave something behind for later, and the next round still has the same shape.
//!
//! The same goes for the memory of a program, which is a map, and for its calls, which are a list. A
//! recording writes down what is read from them and written to them. The variables of a loop are read
//! again in each round, so they wait in registers, and get into the map when the loop is over.
//!
//! The text of the program is the exception. It is compared as a whole and never taken apart, or a
//! recording would interpret the program instead of being a part of it.
//!
//! Everything that a run depends on is a check, so it ends in the same configuration as without
//! recordings, after the same number of steps and rules. The tests compare the two.
//!
//! The configurations at which recordings start and end are called stops. There, the machine can
//! take over at any time, and so it does whenever something can't be replayed.

mod collections;
mod facts;
mod known;
mod program;
mod record;
mod recorder;
mod search;
mod shape;
mod stops;
mod values;
mod words;
mod young;

use crate::engine::Engine;
use crate::machine::Machine;
use crate::run::{Left, Limits, Stop};
use crate::unknowns::{Partial, Pause};
use ferrule_kore::SortKind;
use ferrule_term::{SortId, TermId};
use known::Known;
use program::Exit;
use record::Recording;
use recorder::Recorder;
use search::Search;
use std::rc::Rc;

/// In a debug build, some of these numbers are much smaller. So the tests, whose programs are short,
/// also get to what needs a long run otherwise. What a run ends with never depends on them.
const SMALL: bool = cfg!(debug_assertions);

/// Recording a step takes about as long as this many steps of the machine. So only one step in so
/// many is recorded.
const COST: u64 = 5;
/// A recording that has led nowhere counts so many times. So a program that can't be replayed loses
/// little time.
const FAILED: u64 = 4;
/// Recordings start with this many steps.
const SHORT: u64 = 64;
/// Replaying this many steps saves more time than it takes to start with it.
const WORTH_IT: u64 = 1000;
/// A run that may not apply more rules than this is over before its recordings have paid off.
const SHORT_RUN: u64 = if SMALL { 1 } else { 1 << 18 };
/// A longer recording isn't worth it.
const LONGEST: u64 = 10_000;
/// More integers than this in one configuration take too long to put in and out.
const MOST_HOLES: usize = 4096;
/// A stop with more ways than this has something new every time.
const MOST_WAYS: usize = 256;
/// If there was nothing new for so many rounds, it's worth it to write better code.
const QUIET: u32 = if SMALL { 3 } else { 512 };
/// The recordings start afresh when they need more than this part of the memory of a run.
const SHARE_OF_MEMORY: usize = 8;

/// The recordings of one run.
pub(crate) struct Replay<'a> {
    engine: &'a Engine,
    int: SortId,
    /// The first configuration of the run, in the store of the machine.
    first: TermId,
    known: Known,
    /// How many steps were recorded.
    recorded: u64,
    /// How many steps the next recording needs.
    needed: u64,
    /// The machine goes on alone until it has taken this many steps.
    next: u64,
    /// How many steps it takes alone after something couldn't be replayed.
    pause: u64,
}

impl<'a> Replay<'a> {
    /// A run takes this many steps before it is worth it to record any.
    pub(crate) const FIRST: u64 = SHORT * COST;

    /// None if the definition has no integers, or if the run can't be long enough.
    pub(crate) fn new(engine: &'a Engine, first: TermId, limits: Limits) -> Option<Replay<'a>> {
        if limits.steps <= SHORT_RUN {
            return None;
        }
        let int = engine.definition().sort_with(SortKind::Int)?;
        let known = Known::new(engine, int);
        Some(Replay {
            engine,
            int,
            first,
            known,
            recorded: 0,
            needed: SHORT,
            next: Replay::FIRST,
            pause: SHORT,
        })
    }

    /// How many steps there have to be before it is worth trying again.
    pub(crate) fn next(&self) -> u64 {
        self.next
    }

    /// Goes on from a configuration of the machine for as long as that works. Gives the
    /// configuration that it has reached.
    pub(crate) fn go_on(&mut self, machine: &mut Machine, start: TermId) -> Result<TermId, Stop> {
        let before = machine.depth;
        let reached = self.replay(machine, start)?;
        // Coming here has a price as well. It is worth it if many steps are replayed.
        let is_worth_it = machine.depth - before > WORTH_IT;
        self.pause = if is_worth_it { SHORT } else { (2 * self.pause).min(LONGEST) };
        self.next = machine.depth + self.pause;
        Ok(reached)
    }

    /// Goes on from a configuration of the machine for as long as that works. Gives the
    /// configuration that it has reached.
    fn replay(&mut self, machine: &mut Machine, start: TermId) -> Result<TermId, Stop> {
        let mut configuration = [start, self.first];
        self.known.store.import(machine.store, &mut configuration);
        if self.known.text.is_empty() {
            self.known.read_text(self.engine, configuration[1]);
        }
        self.known.full = machine.limits().memory / SHARE_OF_MEMORY;
        if self.known.store.bytes_used() > self.known.full {
            self.known = Known::new(self.engine, self.int);
            return Ok(start);
        }
        let Some(mut stop) = self.find_stop(machine, &mut configuration[0])? else {
            return Ok(machine.take(&self.known.store, configuration[0]));
        };
        self.known.make_room();
        let mut is_full = false;
        loop {
            let before = machine.left();
            let mut left = before;
            let exit;
            (stop, exit) = self.known.program.run(&mut self.known.store, stop, &mut left);
            machine.pass(before, left);
            let is_last = exit != Exit::Pause || self.known.program.is_full(&self.known.store);
            if is_last || self.known.program.is_crowded() {
                self.known.settle(stop, is_last);
            }
            match exit {
                Exit::Pause => {
                    machine.check_limits()?;
                    self.known.improve();
                }
                Exit::New if self.record(machine, stop)? => {}
                _ => break,
            }
            let known = &mut self.known;
            let has_garbage = is_last && known.store.bytes_used() >= known.program.most_bytes;
            is_full = has_garbage && !known.clean(stop);
            if is_full {
                break;
            }
        }
        let configuration = self.known.configuration(stop);
        let configuration = machine.take(&self.known.store, configuration);
        if is_full {
            self.known = Known::new(self.engine, self.int);
        }
        Ok(configuration)
    }

    /// Goes on step by step to a configuration that is a stop, or that the program comes back to in
    /// each round of a loop.
    fn find_stop(
        &mut self,
        machine: &mut Machine,
        configuration: &mut TermId,
    ) -> Result<Option<usize>, Stop> {
        let mut search = Search::default();
        let most = self.budget(machine);
        for steps in 0..=most {
            let known = &mut self.known;
            let Some(shape) = known.shapes.open(&mut known.store, *configuration) else {
                return Ok(None);
            };
            let is_stop = known.by_shape.contains_key(&shape);
            if is_stop || search.is_best(known, *configuration, shape, steps) {
                self.needed = SHORT;
                return Ok(self.known.start(self.int, *configuration, shape));
            }
            self.needed = SHORT.max(2 * steps);
            if steps == most || !self.step(machine, configuration)? {
                return Ok(None);
            }
        }
        Ok(None)
    }

    /// Applies one rule. False if the machine has to do that.
    fn step(&mut self, machine: &mut Machine, configuration: &mut TermId) -> Result<bool, Stop> {
        let limits = Limits { steps: LONGEST, ..machine.limits() };
        let (engine, store) = (self.engine, &mut self.known.store);
        let definition = engine.definition();
        let mut nothing =
            Recording::new(definition, self.int, Rc::default(), Vec::new(), Vec::new());
        let interrupted = &mut *machine.interrupted;
        let other = Machine::new(engine, &engine.code, store, limits, interrupted);
        let done = other.with_unknowns(&mut nothing).explore(*configuration, 1);
        let left = machine.left();
        match done {
            Ok(Partial { term, pause: Pause::Depth, applied, .. }) if applied <= left.applied => {
                *configuration = term;
                let after = Left { steps: left.steps - 1, applied: left.applied - applied };
                machine.pass(left, after);
                self.recorded += 1;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// How many steps may be recorded now. None if that wouldn't be enough.
    fn budget(&self, machine: &Machine) -> u64 {
        let most = (machine.depth / COST).saturating_sub(self.recorded);
        let most = if most < self.needed.min(LONGEST) { 0 } else { most.min(LONGEST) };
        most.min(machine.left().steps)
    }

    /// Records the way on from a stop, for what is in its holes now. Says whether
    /// there is a new way.
    fn record(&mut self, machine: &mut Machine, stop: usize) -> Result<bool, Stop> {
        let most = self.budget(machine);
        if most == 0 || self.known.stops[stop].paths.len() >= MOST_WAYS {
            return Ok(false);
        }
        let mut recorder = Recorder::new(self, stop);
        let path = recorder.path(machine, most)?;
        let steps = recorder.steps;
        self.recorded += if path.is_some() { steps } else { FAILED * steps };
        self.needed = if path.is_some() { SHORT } else { SHORT.max(2 * steps) };
        let Some(path) = path else { return Ok(false) };
        let own = &mut self.known.stops[stop];
        own.paths.push(path);
        self.known.program.compile(&self.known.store, stop, own);
        self.known.program.most_passes = QUIET;
        self.known.is_improved = false;
        Ok(true)
    }
}
