//! What a run knows from its recordings.

use super::collections::collection;
use super::program::Program;
use super::record::Recording;
use super::shape::{Shapes, in_holes, is_wide};
use super::stops::{Hole, Stopover, visit};
use super::values::{Now, Operand, Origin};
use super::words::{Word, from_word, to_term, to_word};
use super::{MOST_HOLES, SMALL, facts};
use crate::engine::Engine;
use ferrule_term::{Int, SortId, Store, TermId, View};
use hashbrown::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// The code of all stops may have this many instructions.
const MOST_CODE: usize = 1 << 20;
/// The store isn't cleaned up before it has grown by this many bytes, and by so many times its size.
const GARBAGE: (usize, usize) = if SMALL { (1 << 12, 0) } else { (1 << 20, 3) };
/// The young terms have this many bytes before those that are still needed get into the store.
const MOST_YOUNG: usize = if SMALL { 1 << 11 } else { 1 << 20 };
/// The code runs for so many rounds before somebody looks at the clock.
const PASSES: u32 = if SMALL { 7 } else { 1 << 12 };

/// What is known from recordings.
pub(super) struct Known {
    pub(super) store: Store,
    /// The store is full when it has this many bytes.
    pub(super) full: usize,
    spare: Option<Store>,
    pub(super) shapes: Shapes,
    pub(super) stops: Vec<Stopover>,
    /// The stops with each shape.
    pub(super) by_shape: HashMap<TermId, Vec<usize>>,
    /// The shapes that some recording has passed.
    pub(super) passed: HashSet<TermId>,
    /// The parts of the first configuration.
    pub(super) text: Rc<HashSet<TermId>>,
    pub(super) program: Program,
    /// Whether the code relies on facts, as far as it can.
    pub(super) is_improved: bool,
}

impl Known {
    pub(super) fn new(engine: &Engine, int: SortId) -> Known {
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
    pub(super) fn read_text(&mut self, engine: &Engine, first: TermId) {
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
    pub(super) fn holes(&mut self, int: SortId, shape: TermId) -> Vec<Hole> {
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
    pub(super) fn stop(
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
    pub(super) fn start(
        &mut self,
        int: SortId,
        configuration: TermId,
        shape: TermId,
    ) -> Option<usize> {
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
    pub(super) fn configuration(&mut self, stop: usize) -> TermId {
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
    pub(super) fn unknown_configuration(&mut self, stop: usize) -> TermId {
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
    pub(super) fn now(&mut self, stop: usize) -> Vec<Now> {
        let words = self.program.holes(stop).into_iter().zip(self.stops[stop].integers());
        let now = words.map(|(word, integer)| match integer {
            true => Now::Integer(word),
            false => Now::Term(to_term(&mut self.store, word)),
        });
        now.collect()
    }

    /// Puts the terms that are still needed at a stop into the store.
    pub(super) fn settle(&mut self, stop: usize, is_last: bool) {
        self.program.settle(&mut self.store, stop, &self.stops[stop].integers(), is_last);
    }

    /// Writes code that doesn't ask what is certain, if there has been nothing new for a while.
    pub(super) fn improve(&mut self) {
        if !self.is_improved {
            self.program.compile_all(&self.store, &self.stops, &facts::find(&self.stops));
            self.program.most_passes = PASSES;
            self.is_improved = true;
        }
    }

    /// Throws away the terms that nothing needs any more. `stop` is the last one, and what is in its
    /// holes stays. Says whether there is enough room afterwards.
    pub(super) fn clean(&mut self, stop: usize) -> bool {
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
    pub(super) fn make_room(&mut self) -> bool {
        let used = self.store.bytes_used();
        self.program.most_bytes = (used + GARBAGE.0.max(GARBAGE.1 * used)).min(self.full);
        self.program.most_young = MOST_YOUNG.min(self.full);
        used <= self.full / 2 && self.program.len() <= MOST_CODE
    }

    /// Shows each term that is needed later, so that it can be replaced.
    fn visit(&mut self, passed: &mut [TermId], change: &mut dyn FnMut(&mut TermId)) {
        for stop in &mut self.stops {
            change(&mut stop.shape);
            visit(stop.origins.iter_mut().flat_map(Origin::needs_mut), change);
            stop.paths.iter_mut().for_each(|path| path.visit(change));
        }
        passed.iter_mut().for_each(&mut *change);
        self.program.visit(change);
    }
}
