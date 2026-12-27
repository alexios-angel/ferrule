//! Follows every way that a run can go.
//!
//! A state runs until something depends on an unknown value. Then it is split, one state for each
//! case that is possible. When two states come back to the same place in the program, they become
//! one again, so the number of states doesn't double with every branch.

use crate::hooks::{Context, handle};
use crate::question::{GaveUp, Possible, Question, stopped};
use crate::state::State;
use crate::value::ValueId;
use ferrule_engine::{Engine, Pause};
use ferrule_term::{Collection, SortId, Store, TermId, View};
use std::cmp::Reverse;
use std::collections::HashMap;

/// More states than this at the same time are too many cases.
const MOST_STATES: usize = 200;

/// A jump target, or anything else that has to be known, can take this many values.
const MOST_VALUES: usize = 64;

/// The definition that runs, and its terms.
pub struct Side<'e> {
    /// The rules of its language.
    pub engine: &'e Engine,
    /// Its terms.
    pub store: Store,
}

/// What has become of a state.
enum Progress {
    Moved(State),
    Split(Vec<State>),
}

impl Side<'_> {
    /// A term as text.
    pub fn print(&self, term: TermId) -> String {
        self.engine.definition().print(&self.store, term).to_string()
    }

    /// The content of the first cell with this name, such as `<k>`.
    pub fn cell(&self, configuration: TermId, name: &str) -> Option<TermId> {
        let mut open = std::collections::VecDeque::from([configuration]);
        while let Some(term) = open.pop_front() {
            let View::App { symbol, args } = self.store.view(term) else { continue };
            let own = &self.engine.names()[symbol.0 as usize];
            if own == name {
                return args.first().copied();
            }
            if own.starts_with('<') {
                open.extend(args);
            }
        }
        None
    }

    /// Which state to go on with: the one that is deepest inside of something, and then the one
    /// that is first in the program. So the others wait where they can meet it.
    fn order(&self, state: &State) -> (Reverse<usize>, i64) {
        let mut length = 0;
        let mut rest = self.cell(state.term, "<k>");
        while let Some(View::App { args: &[_, next], .. }) = rest.map(|rest| self.store.view(rest))
        {
            (length, rest) = (length + 1, Some(next));
        }
        let at = self.cell(state.term, "<at>").map(|at| self.store.view(at));
        let at = match at {
            Some(View::Int(at)) => i64::try_from(&*at.to_big()).unwrap_or(i64::MAX),
            _ => 0,
        };
        (Reverse(length), at)
    }
}

impl Question<'_> {
    /// Runs the states to every end.
    pub fn explore(&mut self, side: &mut Side, states: Vec<State>) -> Result<Vec<State>, GaveUp> {
        let (mut open, mut done) = (states, Vec::new());
        while !open.is_empty() {
            if (self.interrupted)() {
                return Err(GaveUp::time());
            }
            if open.len() + done.len() > MOST_STATES {
                return Err(GaveUp::because(format!("there are more than {MOST_STATES} cases")));
            }
            let next = (0..open.len()).min_by_key(|&at| side.order(&open[at]));
            let state = open.swap_remove(next.expect("there is one"));
            let depth = if open.is_empty() { u64::MAX } else { 1 };
            match self.advance(side, state, depth)? {
                Progress::Moved(state) if state.finished => self.add(side, &mut done, state),
                Progress::Moved(state) => self.add(side, &mut open, state),
                // They are still at the same place, and would only become one again.
                Progress::Split(states) => open.extend(states),
            }
        }
        Ok(done)
    }

    fn enter(&mut self, state: &mut State) {
        let aliasing = &mut self.context.aliasing;
        aliasing.facts = std::mem::take(&mut state.facts);
        self.context.accesses = std::mem::take(&mut state.accesses);
        self.context.forget_step();
    }

    fn leave(&mut self, state: &mut State) {
        state.facts = std::mem::take(&mut self.context.aliasing.facts);
        state.accesses = std::mem::take(&mut self.context.accesses);
        self.context.forget_step();
    }

    /// Goes on with one state, up to so many steps or until it splits.
    fn advance(
        &mut self,
        side: &mut Side,
        mut state: State,
        depth: u64,
    ) -> Result<Progress, GaveUp> {
        self.enter(&mut state);
        let limits = self.limits();
        let Side { engine, store } = side;
        let result =
            engine.explore(store, state.term, depth, limits, self.interrupted, &mut self.context);
        self.leave(&mut state);
        let partial = result.map_err(|stop| stopped(stop, engine.definition(), store))?;
        self.count_steps(partial.applied);
        state.term = partial.term;
        match partial.pause {
            Pause::Finished => {
                state.finished = true;
                Ok(Progress::Moved(state))
            }
            Pause::Depth => Ok(Progress::Moved(state)),
            Pause::Depends(on) => self.split(side, state, on).map(Progress::Split),
        }
    }

    /// One state for each value of what the next step depends on.
    pub fn split(
        &mut self,
        side: &mut Side,
        state: State,
        on: TermId,
    ) -> Result<Vec<State>, GaveUp> {
        if let Some(('b', condition)) = handle(&side.store, on) {
            let mut states = self.split_on(side, state, ValueId(condition))?;
            for state in &mut states {
                write_out(side, state, on, ValueId(condition))?;
            }
            return Ok(states);
        }
        let unknown = find_unknown(&side.store, on);
        let Some(value) = unknown else {
            return Err(GaveUp::because(format!("this isn't known: {}", side.print(on))));
        };
        let found = self.numbers(&state, value, MOST_VALUES).map_err(|why| GaveUp {
            reason: format!("{}, which decide how this goes on: {}", why.reason, side.print(on)),
            ..why
        })?;
        let mut states = Vec::new();
        for number in found {
            let mut case = state.clone();
            self.assume_number(side, &mut case, value, number)?;
            if case.term == state.term {
                // The next step would depend on the same value, again and again.
                return Err(GaveUp::because(format!("this isn't known: {}", side.print(on))));
            }
            states.push(case);
        }
        Ok(states)
    }

    /// Goes on with a value being this number, for which there is an input.
    fn assume_number(
        &mut self,
        side: &mut Side,
        case: &mut State,
        value: ValueId,
        (number, witness): (ValueId, usize),
    ) -> Result<(), GaveUp> {
        let same = self.context.values.equal(value, number);
        case.assume(&mut self.context.values, same);
        case.witnesses = vec![witness];
        for (old, new) in self.context.values.known_parts(value, number) {
            self.substitute(side, case, old, new)?;
        }
        Ok(())
    }

    /// Every number that a value can have in a state, each with an input. Gives up if there are more
    /// than `most`.
    pub fn numbers(
        &mut self,
        state: &State,
        value: ValueId,
        most: usize,
    ) -> Result<Vec<(ValueId, usize)>, GaveUp> {
        let width = self.context.values.width(value);
        let mut conditions = state.path.clone();
        let mut witnesses = state.witnesses.clone();
        let mut found = Vec::new();
        loop {
            // Each round can be a long question to Z3.
            if (self.interrupted)() {
                return Err(GaveUp::time());
            }
            let index = match self.possible(&conditions, &witnesses) {
                Possible::No => return Ok(found),
                Possible::Yes(index) => index,
                Possible::Maybe(why) => return Err(why),
            };
            if found.len() == most {
                return Err(GaveUp::because(format!("something takes more than {most} values")));
            }
            let values = &mut self.context.values;
            let number = values.evaluate(value, &mut self.inputs[index]);
            let number = values.number(width, &number);
            let same = values.equal(value, number);
            conditions.push(values.not(same));
            witnesses.push(index);
            found.push((number, index));
        }
    }

    /// One state in which a condition holds, and one in which it doesn't, if both are possible.
    pub fn split_on(
        &mut self,
        side: &mut Side,
        state: State,
        condition: ValueId,
    ) -> Result<Vec<State>, GaveUp> {
        let opposite = self.context.values.not(condition);
        let mut sides = Vec::new();
        for literal in [condition, opposite] {
            if let Some(witnesses) = self.witnesses(&state, literal)? {
                sides.push((literal, witnesses));
            }
        }
        // If only one side is possible, it isn't a condition on the input.
        let is_only = sides.len() == 1;
        let is_case = self.context.aliasing.asked.contains(&condition);
        let mut states = Vec::new();
        for (literal, witnesses) in sides {
            let mut case = state.clone();
            case.witnesses = witnesses;
            if is_only {
                case.learn(&mut self.context.values, literal, true);
            } else {
                case.assume(&mut self.context.values, literal);
            }
            if is_case {
                case.cases.insert((condition, literal == condition));
                // For single bytes, not to be apart is an equality as well.
                self.use_equality(side, &mut case, literal)?;
            }
            states.push(case);
        }
        Ok(states)
    }

    /// The inputs that get to a state and make a condition true. There are none in the list if Z3
    /// doesn't know, and no list if there can't be any.
    fn witnesses(
        &mut self,
        state: &State,
        condition: ValueId,
    ) -> Result<Option<Vec<usize>>, GaveUp> {
        let (values, inputs) = (&mut self.context.values, &mut self.inputs);
        let mut witnesses = state.witnesses.clone();
        witnesses.retain(|&index| values.holds(condition, &mut inputs[index]));
        if !witnesses.is_empty() {
            return Ok(Some(witnesses));
        }
        let mut conditions = state.path.clone();
        conditions.push(condition);
        match self.possible(&conditions, &[]) {
            Possible::No => Ok(None),
            Possible::Yes(index) => Ok(Some(vec![index])),
            Possible::Maybe(why) if why.timed_out => Err(why),
            // Going on is always right: at the end, somebody has to show that it is possible.
            Possible::Maybe(_) => Ok(Some(Vec::new())),
        }
    }

    /// If two addresses are the same, one is written like the other from now on.
    fn use_equality(
        &mut self,
        side: &mut Side,
        state: &mut State,
        condition: ValueId,
    ) -> Result<(), GaveUp> {
        match self.context.values.solve(condition) {
            Some((old, new)) => self.substitute(side, state, old, new),
            None => Ok(()),
        }
    }

    /// Puts a value in the place of another one everywhere in a state.
    pub fn substitute(
        &mut self,
        side: &mut Side,
        state: &mut State,
        old: ValueId,
        new: ValueId,
    ) -> Result<(), GaveUp> {
        let mut done = HashMap::new();
        let context = &mut self.context;
        let term = side.store.replace_unknowns(state.term, &mut |store, term| {
            context.replace_in(store, term, old, new, &mut done).unwrap_or(term)
        });
        state.term = term.ok_or_else(|| GaveUp::because("two keys of a map can be the same"))?;
        state.replaced.push((old, new));
        let values = &mut self.context.values;
        for (fact, holds) in state.facts.clone() {
            let fact = values.replace(fact, old, new, &mut done);
            state.learn(values, fact, holds);
        }
        for access in &mut state.accesses {
            let address = access.place.address(values, 0);
            let address = values.replace(address, old, new, &mut done);
            access.place = crate::memory::Place::new(values, address, access.place.size);
            access.when = access.when.map(|when| values.replace(when, old, new, &mut done));
        }
        Ok(())
    }

    /// Adds a state, or makes it one with another that is at the same place.
    fn add(&mut self, side: &mut Side, others: &mut Vec<State>, state: State) {
        for other in others.iter_mut() {
            if let Some(both) = self.merge(side, other, &state) {
                *other = both;
                return;
            }
        }
        others.push(state);
    }
}

fn is_bool(store: &Store, term: TermId) -> bool {
    match store.view(term) {
        View::Bool(_) => true,
        _ => matches!(handle(store, term), Some(('b', _))),
    }
}

/// The first unknown machine value or integer inside a term.
fn find_unknown(store: &Store, term: TermId) -> Option<ValueId> {
    let mut open = vec![term];
    while let Some(term) = open.pop() {
        if let Some(('v' | 'i' | 'b', value)) = handle(store, term) {
            return Some(ValueId(value));
        }
        if store.has_unknowns(term) {
            open.extend(store.parts(term).into_iter().rev());
        }
    }
    None
}

impl Context {
    /// A handle for the same value or memory after a replacement. `None` if it can't be written
    /// down any more.
    fn replace_in(
        &mut self,
        store: &mut Store,
        term: TermId,
        old: ValueId,
        new: ValueId,
        done: &mut HashMap<ValueId, ValueId>,
    ) -> Option<TermId> {
        let View::Unknown { sort, .. } = store.view(term) else { return None };
        let (letter, number) = handle(store, term)?;
        if letter == 'm' {
            let memory = self.memory(number as usize).clone();
            let memory = memory.replace(&mut self.values, old, new, done)?;
            let index = self.memory_index(memory);
            return Some(Context::memory_term(store, sort, index));
        }
        let value = self.values.replace(ValueId(number), old, new, done);
        Some(match letter {
            'v' => self.bits_term(store, sort, value),
            'b' => self.bool_term(store, sort, value),
            _ => self.int_term(store, sort, value),
        })
    }
}

/// Two states as one.
impl Question<'_> {
    /// The two states as one, if they are at the same place and differ in values only.
    pub fn merge(&mut self, side: &mut Side, a: &State, b: &State) -> Option<State> {
        if a.cases != b.cases || side.order(a) != side.order(b) {
            return None;
        }
        let common = a.path.iter().zip(&b.path).take_while(|(a, b)| a == b).count();
        let (condition, either) = self.join_paths(&a.path[common..], &b.path[common..]);
        let mut state = a.clone();
        state.facts.retain(|fact, holds| b.facts.get(fact) == Some(holds));
        state.path.truncate(common);
        let same = a.replaced.iter().zip(&b.replaced).take_while(|(a, b)| a == b).count();
        state.replaced.truncate(same);
        // What was asked about addresses until now stays apart from what merging asks.
        let asked = std::mem::take(&mut self.context.aliasing.asked);
        self.context.aliasing.facts = std::mem::take(&mut state.facts);
        let term = Merger { context: &mut self.context, side, condition, done: HashMap::new() }
            .merge(a.term, b.term);
        state.facts = std::mem::take(&mut self.context.aliasing.facts);
        self.context.aliasing.asked = asked;
        state.term = term?;
        state.assume(&mut self.context.values, either);
        state.witnesses.extend(&b.witnesses);
        state.accesses = self.merge_accesses(a, b, condition);
        Some(state)
    }

    /// A condition that tells two paths apart, and one that says that either was taken.
    fn join_paths(&mut self, a: &[ValueId], b: &[ValueId]) -> (ValueId, ValueId) {
        let values = &mut self.context.values;
        let mut all = |path: &[ValueId]| {
            path.iter().fold(values.bool(true), |all, &condition| values.and(all, condition))
        };
        let (only_a, only_b) = (all(a), all(b));
        // The paths split at one condition. The rest of a path says more, but isn't needed to tell
        // them apart.
        let condition = match (a.first(), b.first()) {
            (Some(&first), Some(&second)) if self.context.values.not(first) == second => first,
            _ => only_a,
        };
        (condition, self.context.values.or(only_a, only_b))
    }

    fn merge_accesses(
        &mut self,
        a: &State,
        b: &State,
        condition: ValueId,
    ) -> Vec<crate::hooks::Access> {
        let same = a.accesses.iter().zip(&b.accesses).take_while(|(a, b)| a == b).count();
        let values = &mut self.context.values;
        let mut all = a.accesses[..same].to_vec();
        let opposite = values.not(condition);
        for (state, when) in [(a, condition), (b, opposite)] {
            for access in &state.accesses[same..] {
                let both = access.when.map_or(when, |own| values.and(own, when));
                all.push(crate::hooks::Access { when: Some(both), ..access.clone() });
            }
        }
        all
    }
}

/// Writes a condition as `true` or `false` where it stands alone, if the state knows it. A rule can
/// have one of these words in its pattern.
fn write_out(
    side: &mut Side,
    state: &mut State,
    on: TermId,
    condition: ValueId,
) -> Result<(), GaveUp> {
    let Some(&holds) = state.facts.get(&condition) else { return Ok(()) };
    let word = if holds { TermId::TRUE } else { TermId::FALSE };
    let term = side.store.replace_unknowns(state.term, &mut |_, term| {
        if term == on { word } else { term }
    });
    state.term = term.ok_or_else(|| GaveUp::because("two keys of a map can be the same"))?;
    Ok(())
}

struct Merger<'a, 's, 'e> {
    context: &'a mut Context,
    side: &'s mut Side<'e>,
    /// The first of the two terms counts if this holds.
    condition: ValueId,
    done: HashMap<(TermId, TermId), TermId>,
}

impl Merger<'_, '_, '_> {
    fn merge(&mut self, a: TermId, b: TermId) -> Option<TermId> {
        if a == b {
            return Some(a);
        }
        if let Some(&done) = self.done.get(&(a, b)) {
            return Some(done);
        }
        let result = stacker::maybe_grow(1 << 16, 1 << 20, || match self.merge_values(a, b) {
            Some(result) => Some(result),
            None => self.merge_parts(a, b),
        })?;
        self.done.insert((a, b), result);
        Some(result)
    }

    /// Machine values, Booleans and memories.
    fn merge_values(&mut self, a: TermId, b: TermId) -> Option<TermId> {
        let store = &self.side.store;
        let sort = self.side.engine.definition().sort_of(store, a);
        let values = (self.context.value(store, a), self.context.value(store, b));
        if let (Ok(left), Ok(right)) = values {
            let widths = [left, right].map(|value| self.context.values.width(value));
            if is_bool(store, a) != is_bool(store, b) || widths[0] != widths[1] {
                return None;
            }
            let value = self.context.values.if_else(self.condition, left, right);
            return Some(match is_bool(store, a) {
                true => self.context.bool_term(&mut self.side.store, sort, value),
                false => self.context.bits_term(&mut self.side.store, sort, value),
            });
        }
        self.merge_memories(sort, a, b)
    }

    fn merge_memories(&mut self, sort: SortId, a: TermId, b: TermId) -> Option<TermId> {
        let store = &self.side.store;
        let names = self.side.engine.names();
        let (left, right) = (
            self.context.memory_of(store, names, a).ok()?,
            self.context.memory_of(store, names, b).ok()?,
        );
        if left.is_nothing() && right.is_nothing() {
            return None;
        }
        let Context { values, aliasing, .. } = &mut *self.context;
        let both = left.merge(&right, values, aliasing, self.condition).ok()?;
        let index = self.context.memory_index(both);
        Some(Context::memory_term(&mut self.side.store, sort, index))
    }

    fn merge_parts(&mut self, a: TermId, b: TermId) -> Option<TermId> {
        let store = &self.side.store;
        let (parts, others) = (store.parts(a), store.parts(b));
        match (store.view(a), store.view(b)) {
            (View::App { symbol, .. }, View::App { symbol: other, .. }) if symbol == other => {
                let parts = self.merge_all(&parts, &others)?;
                Some(self.side.store.app(symbol, &parts))
            }
            (View::List { sort, .. }, View::List { .. }) if parts.len() == others.len() => {
                let parts = self.merge_all(&parts, &others)?;
                Some(self.side.store.list(sort, &parts))
            }
            (View::Map(map), View::Map(other)) if map.size == other.size => {
                let entries = store.entries(map);
                entries.into_iter().try_fold(a, |all, entry| self.merge_entry(all, entry, other))
            }
            _ => None,
        }
    }

    /// A map with an entry made one with that of another map.
    fn merge_entry(
        &mut self,
        map: TermId,
        (key, value): (TermId, TermId),
        other: Collection,
    ) -> Option<TermId> {
        let merged = self.merge(value, self.side.store.get(other, key)?)?;
        let View::Map(map) = self.side.store.view(map) else { return None };
        Some(self.side.store.insert_entry(map, key, merged))
    }

    fn merge_all(&mut self, parts: &[TermId], others: &[TermId]) -> Option<Vec<TermId>> {
        parts.iter().zip(others).map(|(&a, &b)| self.merge(a, b)).collect()
    }
}
