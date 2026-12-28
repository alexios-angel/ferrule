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

mod code;
mod collections;
mod facts;
mod record;
mod shape;
mod young;

use crate::engine::{Engine, Limit, Limits, Stop};
use crate::machine::Machine;
use crate::unknowns::{Partial, Pause};
pub(crate) use code::Left;
use code::{Exit, Path, Program};
use collections::collection;
use ferrule_kore::SortKind;
use ferrule_term::{Int, SortId, Store, TermId, View};
use hashbrown::{HashMap, HashSet};
use record::{Now, Operand, Origin, Recording};
use shape::{Shapes, in_holes, is_wide};
use std::rc::Rc;
use std::sync::Arc;
use young::{Word, to_term, to_word};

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
/// The code of all stops may have this many instructions.
const MOST_CODE: usize = 1 << 20;
/// The store isn't cleaned up before it has grown by this many bytes, and by so many times its size.
const GARBAGE: (usize, usize) = if SMALL { (1 << 12, 0) } else { (1 << 20, 3) };
/// The young terms have this many bytes before those that are still needed get into the store.
const MOST_YOUNG: usize = if SMALL { 1 << 11 } else { 1 << 20 };
/// The code runs for so many rounds before somebody looks at the clock.
const PASSES: u32 = if SMALL { 7 } else { 1 << 12 };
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

/// What is known from recordings.
struct Known {
    store: Store,
    /// The store is full when it has this many bytes.
    full: usize,
    spare: Option<Store>,
    shapes: Shapes,
    stops: Vec<Stopover>,
    /// The stops with each shape.
    by_shape: HashMap<TermId, Vec<usize>>,
    /// The shapes that some recording has passed.
    passed: HashSet<TermId>,
    /// The parts of the first configuration.
    text: Rc<HashSet<TermId>>,
    program: Program,
    /// Whether the code relies on facts, as far as it can.
    is_improved: bool,
}

/// A stop, with the ways that go on from there.
struct Stopover {
    shape: TermId,
    holes: Vec<Hole>,
    /// Where the values in all of its ways come from.
    origins: Vec<Origin>,
    paths: Vec<Path>,
}

/// What goes into a hole.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Hole {
    Integer,
    Term,
    /// A map, and after it the values that some of its keys have by now.
    Memory(Vec<Entry>),
}

/// A value that isn't in its map yet. So a variable of the program can stay in a register.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Entry {
    /// The hole that holds its key, which is an integer.
    key: usize,
    /// Whether the value is an integer, and not a term.
    is_integer: bool,
}

impl Stopover {
    /// For each word, whether it is an integer, and not a term. A hole can take several words.
    fn integers(&self) -> Vec<bool> {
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
    fn places(&self) -> Vec<usize> {
        let mut next = 0;
        let place = |hole: &Hole| {
            let more = if let Hole::Memory(entries) = hole { entries.len() } else { 0 };
            next += 1 + more;
            next - 1 - more
        };
        self.holes.iter().map(place).collect()
    }
}

/// The integer or the term that is in a register.
fn from_word(store: &mut Store, word: Word, is_integer: bool) -> TermId {
    if is_integer { store.small_int(word) } else { to_term(store, word) }
}

impl Known {
    fn new(engine: &Engine, int: SortId) -> Known {
        Known {
            store: Store::above(Arc::clone(&engine.definition().store)),
            full: 0,
            spare: None,
            shapes: Shapes::new(engine, int),
            stops: Vec::new(),
            by_shape: HashMap::new(),
            passed: HashSet::new(),
            text: Rc::default(),
            program: Program::default(),
            is_improved: false,
        }
    }

    /// Remembers the text of the program, which is whatever the first configuration consists of.
    fn read_text(&mut self, engine: &Engine, first: TermId) {
        let (mut text, mut open) = (HashSet::new(), vec![first]);
        while let Some(term) = open.pop() {
            match self.store.view(term) {
                View::App { symbol, args } if !args.is_empty() => {
                    // What is in a cell changes, even if it is the same again later.
                    let is_cell = engine.names()[symbol.0 as usize].starts_with("Lbl'-LT-'");
                    let is_new = is_cell || text.insert(term);
                    open.extend(if is_new { args } else { &[] });
                }
                // A list holds what a program reads and prints, or its calls.
                View::List { .. } => {}
                _ => open.extend(self.store.parts(term)),
            }
        }
        self.set_text(text);
    }

    fn set_text(&mut self, text: HashSet<TermId>) {
        self.text = Rc::new(text);
        self.shapes.set_text(Rc::clone(&self.text));
    }

    /// What goes into each hole of a shape, as long as nothing has to be written into a map.
    fn holes(&mut self, int: SortId, shape: TermId) -> Vec<Hole> {
        let mut holes = Vec::new();
        Shapes::fill(&mut self.store, shape, &mut |store, hole| {
            let is_integer = matches!(store.view(hole), View::Unknown { sort, .. } if sort == int);
            let is_integer = is_integer && !is_wide(store, hole);
            holes.push(if is_integer { Hole::Integer } else { Hole::Term });
            shape
        });
        holes
    }

    /// The stop with this shape and these holes, which may be new. The way there started at the stop
    /// `from`, and has `words` at its end.
    fn stop(
        &mut self,
        from: Option<usize>,
        shape: TermId,
        holes: Vec<Hole>,
        words: &[Operand],
    ) -> usize {
        let known = self.by_shape.entry(shape).or_default();
        if let Some(&stop) = known.iter().find(|&&stop| self.stops[stop].holes == holes) {
            return stop;
        }
        let stop = self.program.add_stop(from, words);
        known.push(stop);
        let origins = vec![Origin::Hole; words.len()];
        self.stops.push(Stopover { shape, holes, origins, paths: Vec::new() });
        stop
    }

    /// Makes a stop of a configuration without unknowns, and puts everything into its holes.
    fn start(&mut self, int: SortId, configuration: TermId, shape: TermId) -> Option<usize> {
        let holes = in_holes(&self.store, configuration, shape, MOST_HOLES)?;
        let nothing: Vec<Operand> = holes.iter().map(|_| Operand::Known(0)).collect();
        let kinds = self.holes(int, shape);
        let stop = self.stop(None, shape, kinds, &nothing);
        let words = holes.into_iter().zip(self.stops[stop].integers());
        let words = words.map(|(hole, integer)| match self.store.view(hole) {
            View::Int(Int::Small(value)) if integer => value,
            _ => to_word(&self.store, hole),
        });
        let words: Vec<Word> = words.collect();
        self.program.fill(stop, &words);
        Some(stop)
    }

    /// The configuration at a stop.
    fn configuration(&mut self, stop: usize) -> TermId {
        let own = &self.stops[stop];
        let (words, places) = (self.program.holes(stop), own.places());
        let mut holes = places.iter().zip(&own.holes);
        Shapes::fill(&mut self.store, own.shape, &mut |store, _| {
            let (&place, hole) = holes.next().expect("there is one for each hole");
            let whole = from_word(store, words[place], *hole == Hole::Integer);
            let Hole::Memory(entries) = hole else { return whole };
            entries.iter().zip(&words[place + 1..]).fold(whole, |map, (entry, &value)| {
                let key = store.small_int(words[places[entry.key]]);
                let value = from_word(store, value, entry.is_integer);
                store.insert_entry(collection(store, map), key, value)
            })
        })
    }

    /// The same for the start of a recording: each hole has the unknown value with its number.
    fn unknown_configuration(&mut self, stop: usize) -> TermId {
        let own = &self.stops[stop];
        let mut values = own.places().into_iter();
        Shapes::fill(&mut self.store, own.shape, &mut |store, hole| {
            let View::Unknown { sort, .. } = store.view(hole) else { unreachable!("it is a hole") };
            let value = values.next().expect("there is one for each hole");
            let value = u32::try_from(value).expect("the holes are limited");
            Recording::term(store, sort, value, is_wide(store, hole))
        })
    }

    /// What the holes of a stop have in them.
    fn now(&mut self, stop: usize) -> Vec<Now> {
        let words = self.program.holes(stop).into_iter().zip(self.stops[stop].integers());
        let now = words.map(|(word, integer)| match integer {
            true => Now::Integer(word),
            false => Now::Term(to_term(&mut self.store, word)),
        });
        now.collect()
    }

    /// Puts the terms that are still needed at a stop into the store.
    fn settle(&mut self, stop: usize, is_last: bool) {
        self.program.settle(&mut self.store, stop, &self.stops[stop].integers(), is_last);
    }

    /// Writes code that doesn't ask what is certain, if there has been nothing new for a while.
    fn improve(&mut self) {
        if !self.is_improved {
            self.program.compile_all(&self.store, &self.stops, &facts::find(&self.stops));
            self.program.most_passes = PASSES;
            self.is_improved = true;
        }
    }

    /// Throws away the terms that nothing needs any more. `stop` is the last one, and what is in its
    /// holes stays. Says whether there is enough room afterwards.
    fn clean(&mut self, stop: usize) -> bool {
        let text = self.passed.len();
        let mut passed: Vec<TermId> =
            self.passed.drain().chain(self.text.iter().copied()).collect();
        // These two sets are seen as one list, and `text` says where the second one starts.
        let words = self.program.holes(stop).into_iter().zip(self.stops[stop].integers());
        let words: Vec<(Word, bool)> = words.collect();
        let is_term = |&&(_, integer): &&(Word, bool)| !integer;
        let terms = words.iter().filter(is_term);
        let mut roots: Vec<TermId> =
            terms.map(|&(word, _)| to_term(&mut self.store, word)).collect();
        let held = roots.len();
        self.visit(&mut passed, &mut |term| roots.push(*term));
        self.store.collect(0, &mut roots, &mut self.spare);
        let mut new = roots[held..].iter();
        self.visit(&mut passed, &mut |term| *term = *new.next().expect("they are the same ones"));
        let mut new = roots[..held].iter();
        let words = words.iter().map(|&(word, integer)| match integer {
            true => word,
            false => to_word(&self.store, *new.next().expect("they are the same ones")),
        });
        let words: Vec<Word> = words.collect();
        self.program.fill(stop, &words);
        self.program.fill_terms(&self.store);
        self.set_text(passed.split_off(text).into_iter().collect());
        self.passed.extend(passed);
        self.shapes.forget();
        self.by_shape.clear();
        for (stop, place) in self.stops.iter().zip(0..) {
            self.by_shape.entry(stop.shape).or_default().push(place);
        }
        self.make_room()
    }

    /// Sets the size at which the store is cleaned up again. Says whether there is enough room.
    fn make_room(&mut self) -> bool {
        let used = self.store.bytes_used();
        self.program.most_bytes = (used + GARBAGE.0.max(GARBAGE.1 * used)).min(self.full);
        self.program.most_young = MOST_YOUNG.min(self.full);
        used <= self.full / 2 && self.program.len() <= MOST_CODE
    }

    /// Shows each term that is needed later, so that it can be replaced.
    fn visit(&mut self, passed: &mut [TermId], change: &mut dyn FnMut(&mut TermId)) {
        for stop in &mut self.stops {
            change(&mut stop.shape);
            code::visit(stop.origins.iter_mut().flat_map(Origin::needs_mut), change);
            stop.paths.iter_mut().for_each(|path| path.visit(change));
        }
        passed.iter_mut().for_each(&mut *change);
        self.program.visit(change);
    }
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
        let done = engine.explore(store, *configuration, 1, limits, interrupted, &mut nothing);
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

/// Looks for the best stop in a loop.
#[derive(Default)]
struct Search {
    /// What came after the first item of each continuation, for the last configuration of each shape,
    /// and after how many steps that was.
    before: HashMap<TermId, (Vec<TermId>, u64)>,
    best: Option<Best>,
}

/// The configuration of a round after which the least is left to be done.
struct Best {
    shape: TermId,
    rests: Vec<TermId>,
    /// The step at which the round is over.
    end: u64,
}

impl Search {
    /// Whether the program has come back to the best place to stop at.
    fn is_best(&mut self, known: &Known, configuration: TermId, shape: TermId, step: u64) -> bool {
        let Known { shapes, store, .. } = known;
        let rests = shapes.rests(store, configuration);
        if let Some(best) = &mut self.best {
            if best.shape == shape && shapes.all_end_with(store, &rests, &best.rests) {
                return step >= best.end;
            }
            // As much is left to be done after each step of the same item, and the first one of these
            // is as good as any.
            let is_other = step < best.end && best.rests != rests;
            if is_other && shapes.all_end_with(store, &best.rests, &rests) {
                (best.shape, best.rests) = (shape, rests);
            }
            return false;
        }
        if let Some((old, at)) = self.before.get(&shape)
            && shapes.all_end_with(store, &rests, old)
        {
            self.best = Some(Best { shape, rests, end: 2 * step - at });
            return false;
        }
        self.before.insert(shape, (rests, step));
        false
    }
}

/// One recording while it is made.
struct Recorder<'r> {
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
    steps: u64,
    applied: u64,
}

impl<'r> Recorder<'r> {
    fn new<'a: 'r>(replay: &'r mut Replay<'a>, stop: usize) -> Recorder<'r> {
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
    fn path(&mut self, machine: &mut Machine, most: u64) -> Result<Option<Path>, Stop> {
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
            let done = engine.explore(store, self.configuration, 1, limits, interrupted, unknowns);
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
