//! Two states as one.

use crate::hooks::{Access, Context};
use crate::join::{How, join};
use crate::memory::Memory;
use crate::question::Question;
use crate::side::Side;
use crate::state::State;
use crate::value::{ValueId, Values};

/// Joins two states. The first of two values counts if this holds.
struct Choice(ValueId);

impl How for Choice {
    fn value(&mut self, values: &mut Values, all: &[ValueId]) -> ValueId {
        values.if_else(self.0, all[0], all[1])
    }

    fn memory(&mut self, context: &mut Context, all: &[Memory]) -> Option<Memory> {
        let Context { values, aliasing, .. } = context;
        all[0].merge(&all[1], values, aliasing, self.0).ok()
    }
}

impl Question<'_> {
    /// The two states as one, if they are at the same place and differ in values only.
    pub fn merge(&mut self, side: &mut Side, a: &State, b: &State) -> Option<State> {
        if a.cases != b.cases || side.order(a.term) != side.order(b.term) {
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
        let term = join(&mut self.context, side, &[a.term, b.term], &mut Choice(condition));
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

    fn merge_accesses(&mut self, a: &State, b: &State, condition: ValueId) -> Vec<Access> {
        let same = a.accesses.iter().zip(&b.accesses).take_while(|(a, b)| a == b).count();
        let values = &mut self.context.values;
        let mut all = a.accesses[..same].to_vec();
        let opposite = values.not(condition);
        for (state, when) in [(a, condition), (b, opposite)] {
            for access in &state.accesses[same..] {
                let both = access.when.map_or(when, |own| values.and(own, when));
                all.push(Access { when: Some(both), ..access.clone() });
            }
        }
        all
    }
}
