//! Proves the simplification rules that a question has used.
//!
//! A rule is proved once for each kind of argument, unless its author vouches for it.

use crate::gave_up::GaveUp;
use crate::hooks::{Bindings, Rule, handle};
use crate::memory::Aliasing;
use crate::question::{Possible, Question};
use crate::state::State;
use crate::value::ValueId;
use ferrule_term::{Store, TermId, View};

impl Question<'_> {
    /// Proves every rule that was used and that nobody vouches for.
    pub fn prove_rules(&mut self, store: &mut Store) -> Result<(), GaveUp> {
        // Without the rules, so that none is used to prove itself.
        let rules = std::mem::take(&mut self.context.rules);
        for (&(index, _), bound) in &rules.used {
            let rule = &rules.list[index];
            let bound = self.any_like(store, bound);
            self.prove(store, rule, &bound).map_err(|why| GaveUp {
                reason: format!(
                    "the simplification rule at {} was used: {}",
                    rule.place, why.reason
                ),
                ..why
            })?;
        }
        self.context.rules = rules;
        Ok(())
    }

    /// The same bindings with a new unknown value in the place of each one that isn't known.
    fn any_like(&mut self, store: &mut Store, bound: &Bindings) -> Bindings {
        let mut like = Bindings::new();
        for (&name, &term) in bound {
            let new = match (handle(store, term), store.view(term)) {
                (Some((letter, value)), View::Unknown { sort, .. }) => {
                    let values = &mut self.context.values;
                    let width = values.width(ValueId(value));
                    let value = values.input(&format!("rule{}", like.len()), width);
                    match letter {
                        'b' => self.context.bool_term(store, sort, value),
                        'i' => self.context.int_term(store, sort, value),
                        _ => self.context.bits_term(store, sort, value),
                    }
                }
                _ => term,
            };
            like.insert(name, new);
        }
        like
    }

    fn prove(&mut self, store: &mut Store, rule: &Rule, bound: &Bindings) -> Result<(), GaveUp> {
        self.context.aliasing = Aliasing::default();
        let undefined = |_| GaveUp::because("one of its sides may have no value");
        let requires = self.context.work_out(store, &rule.requires, bound).map_err(undefined)?;
        let requires = self.context.value(store, requires).map_err(undefined)?;
        let mut state = State::new(TermId::TRUE, Vec::new());
        state.assume(&mut self.context.values, requires);
        self.context.aliasing.facts = state.facts;
        let left = self.context.work_out(store, &rule.left, bound).map_err(undefined)?;
        let right = self.context.work_out(store, &rule.right, bound).map_err(undefined)?;
        let same = self.context.same(store, left, right).map_err(undefined)?;
        let differ = self.context.values.not(same);
        match self.possible(&[requires, differ], &[]) {
            Possible::No => Ok(()),
            Possible::Yes(_) => Err(GaveUp::because("its two sides aren't always equal")),
            Possible::Maybe(why) => Err(why),
        }
    }
}
