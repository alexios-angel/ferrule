//! Finds out what always holds when two programs meet in a loop.
//!
//! Each way to get to a meeting point is a sample. What is learned holds for every sample, and that
//! is proved: a value is the same in all of them, or it follows from another one, or else nothing
//! is known about it any more.

mod conditions;
mod relations;

use conditions::Used;
pub(crate) use conditions::add_limits;

use crate::decide::Joint;
use ferrule_symbolic::{
    Chunk, Context, Frame, GaveUp, How, MEMORY, Memory, Obstacle, Place, Question, Side, Start,
    State, ValueId, Values, join, put_together,
};
use ferrule_term::TermId;
use std::collections::HashMap;

/// A point where both programs are at the start of the same round.
pub(crate) struct Meeting {
    /// Its number, which is part of the name of everything unknown here.
    pub(crate) number: usize,
    /// The places in the original and in the proposed program.
    pub(crate) places: [i64; 2],
    /// What has the same value in both, if the hint is right.
    pub(crate) variables: Result<Vec<[TermId; 2]>, String>,
    pub(crate) samples: Vec<Sample>,
    /// Whether the first rounds were followed to get more samples.
    pub(crate) has_looked_closer: bool,
    /// What the changing values were compared with in a round.
    pub(crate) limits: Vec<Limit>,
    /// Two runs that start here with everything that is possible.
    pub(crate) start: Option<Joint>,
}

/// Something that stays the same in a loop.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limit {
    value: ValueId,
    /// How wide the values are that it is compared with.
    bits: u32,
}

/// One way to get to a meeting point, for all inputs that go this way.
pub(crate) struct Sample {
    /// The number of the point where both runs have started, or `None` for the start.
    pub(crate) from: Option<usize>,
    pub(crate) joint: Joint,
    /// Conditions that were asked about, and whether they always hold here.
    pub(crate) known: HashMap<ValueId, bool>,
}

/// What a value is in each sample.
type Seen = Vec<ValueId>;

/// What it takes to learn something from the samples.
struct Learner<'l, 'q, 'i> {
    question: &'q mut Question<'i>,
    samples: &'l mut [Sample],
    frames: &'l [Frame],
    tag: String,
    /// The values that nothing is known about, each with what it is in the samples.
    unknowns: Vec<(ValueId, Seen)>,
    /// What has the same value in the original and in the proposed program, as a hint says.
    hinted: Vec<[Seen; 2]>,
    limits: Vec<Limit>,
}

impl Meeting {
    /// What is part of the name of every value and memory that is only unknown here.
    pub(crate) fn tag(&self) -> String {
        format!("_loop{}_", self.number)
    }

    /// Two runs from here on that stand for all samples.
    pub(crate) fn learn(
        &mut self,
        question: &mut Question,
        sides: &mut [Side; 2],
        frames: &[Frame],
    ) -> Result<Joint, GaveUp> {
        let mut learner = Learner {
            question,
            tag: self.tag(),
            samples: &mut self.samples,
            frames,
            unknowns: Vec::new(),
            hinted: Vec::new(),
            limits: self.limits.clone(),
        };
        let variables = self.variables.as_ref().map_err(|why| wrong_hint(why))?;
        learner.take_hints(sides, variables)?;
        let terms = learner.configurations(sides)?;
        let used = learner.used()?;
        let path = learner.conditions(&used)?;
        Ok(learner.start(terms, &path, used))
    }
}

/// Collects the values that can differ between the samples, or replaces them by what was found.
struct Collector<'c> {
    frames: &'c [Frame],
    /// What each sample knows about addresses.
    facts: Vec<HashMap<ValueId, bool>>,
    tag: String,
    seen: Vec<Seen>,
    found: HashMap<Seen, ValueId>,
    /// A visible byte of the memory can have changed.
    is_written: bool,
    /// How many other memories with an unknown start there are.
    made: usize,
}

impl How for Collector<'_> {
    fn value(&mut self, _: &mut Values, all: &[ValueId]) -> ValueId {
        if let Some(&found) = self.found.get(all) {
            return found;
        }
        if !self.seen.iter().any(|seen| seen == all) {
            self.seen.push(all.to_vec());
        }
        all[0]
    }

    fn memory(&mut self, context: &mut Context, all: &[Memory]) -> Option<Memory> {
        let has_one_start = all.iter().all(|memory| memory.start == all[0].start);
        let is_visible = matches!(&all[0].start, Start::Input(name) if name.starts_with(MEMORY));
        let chunks = all.iter().flat_map(|memory| &memory.chunks);
        let places = chunks.map(|chunk| (chunk.place, chunk.big));
        let mut memory = Memory::new(all[0].start.clone());
        memory.is_shared = all.iter().any(|memory| memory.is_shared);
        let places = if is_visible {
            let own = self.own_places(&context.values, places, &mut memory, all);
            self.is_written |= !has_one_start;
            if self.is_written {
                memory.start = Start::Input(format!("{MEMORY}{}", self.tag).into());
            }
            own
        } else {
            if !has_one_start {
                self.made += 1;
                memory.start = Start::Input(format!("other{}{}", self.tag, self.made).into());
            }
            put_together(places, &context.values)
        };
        for (place, big) in places {
            let Some(values) = self.load(context, all, place, big)? else { continue };
            let value = self.value(&mut context.values, &values);
            memory.chunks.push(Chunk { place, value, big });
        }
        memory.chunks.sort_unstable();
        Some(memory)
    }
}

impl Collector<'_> {
    /// The places in the stack frames. Everything else is the same in both programs, so what was
    /// written there can be forgotten.
    fn own_places(
        &mut self,
        values: &Values,
        places: impl Iterator<Item = (Place, bool)>,
        memory: &mut Memory,
        all: &[Memory],
    ) -> Vec<(Place, bool)> {
        let is_own = |place: Place| {
            self.frames.iter().any(|frame| frame.has(place, values.width(place.base)))
        };
        let (own, others): (Vec<_>, Vec<_>) = places.partition(|&(place, _)| is_own(place));
        self.is_written |= !others.is_empty();
        let mut forgotten =
            all.iter().flat_map(|memory| &memory.chunks).filter(|chunk| !is_own(chunk.place));
        // Whoever finds such an address can use it.
        memory.is_shared |= forgotten.any(|chunk| {
            is_of_frame(values, self.frames, chunk.value)
                || is_of_frame(values, self.frames, chunk.place.base)
        });
        // What the caller has put there, such as the address to return to.
        let callers = self.frames.iter().filter(|frame| frame.end > 0).map(|frame| {
            let size = u32::try_from(frame.end).unwrap_or(u32::MAX);
            (Place { size, ..frame.pointer }, false)
        });
        put_together(own.into_iter().chain(callers), values)
    }

    /// What each sample has at a place. The inner `None` says that one of them has nothing there, so
    /// that nothing can be read there from now on.
    #[allow(clippy::option_option)]
    fn load(
        &mut self,
        context: &mut Context,
        all: &[Memory],
        place: Place,
        big: bool,
    ) -> Option<Option<Seen>> {
        let mut values = Vec::new();
        for (memory, facts) in all.iter().zip(&self.facts) {
            context.aliasing.facts.clone_from(facts);
            match memory.load(&mut context.values, &mut context.aliasing, place, big) {
                Ok(value) => values.push(value),
                Err(Obstacle::Empty) => return Some(None),
                Err(_) => return None,
            }
        }
        Some(Some(values))
    }
}

fn wrong_hint(why: &str) -> GaveUp {
    GaveUp::because(format!("a hint can't be used: {why}"))
}

/// Whether a value was made from an address in one of the stack frames.
fn is_of_frame(values: &Values, frames: &[Frame], value: ValueId) -> bool {
    frames.iter().any(|frame| values.share_unknowns(value, frame.pointer.base))
}

/// Making one state out of the samples.
impl<'l> Learner<'l, '_, '_> {
    fn width(&self, seen: &Seen) -> u32 {
        self.question.context.values.width(seen[0])
    }

    fn take_hints(
        &mut self,
        sides: &mut [Side; 2],
        variables: &[[TermId; 2]],
    ) -> Result<(), GaveUp> {
        let [original, proposed] = sides;
        for &[first, second] in variables {
            let first = self.named(original, first, |joint| &joint.original)?;
            let second = self.named(proposed, second, |joint| &joint.proposed)?;
            self.hinted.push([first, second]);
        }
        Ok(())
    }

    /// What something that a hint names has in each sample.
    fn named(
        &mut self,
        side: &mut Side,
        name: TermId,
        state: fn(&Joint) -> &State,
    ) -> Result<Seen, GaveUp> {
        let values =
            self.samples.iter().map(|one| self.question.value_of(side, state(&one.joint), name));
        values.collect::<Result<_, _>>().map_err(|why| wrong_hint(&why.reason))
    }

    /// The configurations of both programs with what is known about each value in them.
    fn configurations(&mut self, sides: &mut [Side; 2]) -> Result<[TermId; 2], GaveUp> {
        let mut collector = self.collector();
        self.join_both(sides, &mut collector)?;
        let mut all = std::mem::take(&mut collector.seen);
        // A narrow value can explain a wide one, but hardly the other way round.
        all.sort_by_key(|seen| self.width(seen));
        for seen in all {
            let value = self.explain(&seen)?;
            collector.found.insert(seen, value);
        }
        let mut terms = self.join_both(sides, &mut collector)?;
        for (side, term) in sides.iter_mut().zip(&mut terms) {
            // Not before, because what the next calls give has nothing to do with the last ones.
            *term = self.question.allow_calls(side, *term, &self.tag)?;
        }
        Ok(terms)
    }

    fn collector(&self) -> Collector<'l> {
        let facts = self.samples.iter().map(|sample| sample.joint.proposed.facts.clone());
        Collector {
            frames: self.frames,
            facts: facts.collect(),
            tag: self.tag.clone(),
            seen: Vec::new(),
            found: HashMap::new(),
            is_written: false,
            made: 0,
        }
    }

    /// The configurations of both programs, the original first. The values of the proposed program
    /// are collected first, because they are easier to understand.
    fn join_both(
        &mut self,
        sides: &mut [Side; 2],
        collector: &mut Collector,
    ) -> Result<[TermId; 2], GaveUp> {
        collector.made = 0;
        let mut terms = [TermId::TRUE; 2];
        for number in [1, 0] {
            let joints = self.samples.iter().map(|sample| &sample.joint);
            let all: Vec<TermId> = joints
                .map(|joint| if number == 0 { joint.original.term } else { joint.proposed.term })
                .collect();
            let joined = join(&mut self.question.context, &mut sides[number], &all, collector);
            terms[number] = joined.ok_or_else(|| {
                let program = ["original", "proposed program"][number];
                GaveUp::because(format!("the {program} isn't at the same point in every round"))
            })?;
        }
        Ok(terms)
    }

    /// Two runs that start with this.
    fn start(&mut self, terms: [TermId; 2], path: &[ValueId], used: Vec<Used>) -> Joint {
        let mut proposed = State::new(terms[1], Vec::new());
        let values = &mut self.question.context.values;
        for &condition in path {
            proposed.assume(values, condition);
        }
        let inputs = &mut self.question.inputs;
        proposed.witnesses = (0..inputs.len())
            .filter(|&index| {
                path.iter().all(|&condition| values.holds(condition, &mut inputs[index]))
            })
            .collect();
        let mut original = State { term: terms[0], ..proposed.clone() };
        original.accesses = used.into_iter().map(|used| used.access).collect();
        Joint { original, proposed }
    }
}
