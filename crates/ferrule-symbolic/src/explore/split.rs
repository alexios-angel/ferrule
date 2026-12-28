//! One state for each case.

use crate::gave_up::GaveUp;
use crate::hooks::{Context, handle};
use crate::memory::Place;
use crate::question::{Possible, Question};
use crate::show::Printer;
use crate::side::Side;
use crate::state::State;
use crate::value::ValueId;
use ferrule_term::{Store, TermId, View};
use std::collections::HashMap;

/// A jump target, or anything else that has to be known, can take this many values.
const MOST_VALUES: usize = 64;

impl Question<'_> {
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
            return Err(GaveUp::because(format!("this isn't known: {}", self.show(side, on))));
        };
        let found = self.numbers(&state, value, MOST_VALUES).map_err(|why| {
            let on = self.show(side, on);
            GaveUp { reason: format!("{}, which decide how this goes on: {on}", why.reason), ..why }
        })?;
        let mut states = Vec::new();
        for number in found {
            let mut case = state.clone();
            self.assume_number(side, &mut case, value, number)?;
            if case.term == state.term {
                // The next step would depend on the same value, again and again.
                return Err(GaveUp::because(format!("this isn't known: {}", self.show(side, on))));
            }
            states.push(case);
        }
        Ok(states)
    }

    /// A term for people to read, with formulas for the values in it.
    fn show(&mut self, side: &mut Side, term: TermId) -> String {
        let mut printer = Printer::new(&mut self.context.values);
        let mut formula =
            |store: &mut Store, part: TermId| match (handle(store, part), store.view(part)) {
                (Some(('v' | 'b' | 'i', value)), View::Unknown { sort, .. }) => {
                    store.unknown(sort, &printer.print(ValueId(value)), 0)
                }
                _ => part,
            };
        let term = side.store.replace_unknowns(term, &mut formula).unwrap_or(term);
        side.show(term)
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
            access.place = Place::new(values, address, access.place.size);
            access.when = access.when.map(|when| values.replace(when, old, new, &mut done));
        }
        Ok(())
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
