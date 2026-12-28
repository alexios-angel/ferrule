//! Follows every way that a run can go.
//!
//! A state runs until something depends on an unknown value. Then it is split, one state for each
//! case that is possible. When two states come back to the same place in the program, they become
//! one again, so the number of states doesn't double with every branch.

mod merge;
mod split;

use crate::gave_up::{GaveUp, stopped};
use crate::question::Question;
use crate::side::Side;
use crate::state::State;
use ferrule_engine::Pause;
use std::collections::BTreeSet;

/// More states than this at the same time are too many cases.
const MOST_STATES: usize = 200;

/// What has become of a state.
enum Progress {
    Moved(State),
    Split(Vec<State>),
}

impl Question<'_> {
    /// Runs the states to every end.
    pub fn explore(&mut self, side: &mut Side, states: Vec<State>) -> Result<Vec<State>, GaveUp> {
        self.explore_until(side, states, &BTreeSet::new())
    }

    /// Runs the states until they end or come to one of these places.
    pub fn explore_until(
        &mut self,
        side: &mut Side,
        states: Vec<State>,
        places: &BTreeSet<i64>,
    ) -> Result<Vec<State>, GaveUp> {
        let (mut open, mut done) = (states, Vec::new());
        while !open.is_empty() {
            if (self.interrupted)() {
                return Err(GaveUp::time());
            }
            if open.len() + done.len() > MOST_STATES {
                return Err(GaveUp::because(format!("there are more than {MOST_STATES} cases")));
            }
            let next = (0..open.len()).min_by_key(|&at| side.order(open[at].term));
            let state = open.swap_remove(next.expect("there is one"));
            let depth = if open.is_empty() && places.is_empty() { u64::MAX } else { 1 };
            let place = side.enters(state.term).filter(|place| places.contains(place));
            match self.advance(side, state, depth)? {
                Progress::Moved(state) if state.finished => self.add(side, &mut done, state),
                Progress::Moved(state) if place.is_some() => {
                    self.add(side, &mut done, State { met: place, ..state });
                }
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
