//! Goes on from where a claim starts to where it leads.

use super::fit::Fit;
use super::{GaveUp, Halt, Prover, State, name};
use ferrule_kore::{Rule, readable};
use ferrule_term::{Store, TermId, View};
use std::collections::{HashMap, HashSet};

/// A variable of a claim under a name that no other one has.
fn renamed(store: &mut Store, variable: TermId, end: &str) -> TermId {
    let View::Unknown { sort, name, width } = store.view(variable) else {
        unreachable!("only unknowns are replaced")
    };
    let View::String(name) = store.view(name) else { unreachable!("a name is a string") };
    let name = readable(name.strip_prefix("Var").unwrap_or(name)) + end;
    store.unknown(sort, &name, width)
}

/// A claim with variables of its own.
pub(super) struct Instance {
    pub(super) left: TermId,
    pub(super) right: TermId,
    pub(super) requires: TermId,
    pub(super) ensures: TermId,
    /// Its variables.
    pub(super) variables: HashSet<TermId>,
}

impl Prover<'_, '_> {
    /// Goes to where a claim says that this configuration gets.
    pub(super) fn use_claim(&mut self, configuration: TermId) -> Result<Option<State>, Halt> {
        let known = self.numbers.path.len();
        let mut sometimes = None;
        for index in 0..self.definition().claims.len() {
            let (instance, fit) = self.fit_claim(index, configuration)?;
            if let Fit::Always(bound) = &fit
                && let Some(state) = self.after_claim(&instance, bound)
            {
                self.used.insert(index);
                return Ok(Some(state));
            }
            if let Fit::Sometimes(condition) = fit {
                let path = self.numbers.path.clone();
                sometimes = sometimes.or(Some((condition, path)));
            }
            self.numbers.path.truncate(known);
        }
        if let Some((condition, path)) = sometimes {
            // The path says what the variables of that claim stand for.
            self.numbers.path = path;
            return Err(Halt::Depends(condition));
        }
        Ok(None)
    }

    /// Whether a configuration is where a claim starts.
    fn fit_claim(
        &mut self,
        index: usize,
        configuration: TermId,
    ) -> Result<(Instance, Fit), GaveUp> {
        let claim = &self.definition().claims[index];
        self.copies += 1;
        let instance = self.instance(claim, &format!("#{}", self.copies));
        let sides = [instance.left, instance.requires];
        let place = format!("{} is about this", name(claim));
        let fit = self.fit(sides, &instance.variables, configuration, &place)?;
        Ok((instance, fit))
    }

    /// Where a claim leads, if its variables stand for these terms.
    fn after_claim(&mut self, claim: &Instance, bound: &HashMap<TermId, TermId>) -> Option<State> {
        let configuration = self.put_in(claim.right, bound)?;
        let assume = Some(self.put_in(claim.ensures, bound)?);
        Some(State { configuration, path: self.numbers.path.clone(), assume, has_moved: true })
    }

    /// The claim with another name for each variable.
    pub(super) fn instance(&mut self, claim: &Rule, end: &str) -> Instance {
        let mut variables = HashSet::new();
        let mut rename = |store: &mut Store, term| {
            let new = renamed(store, term, end);
            variables.insert(new);
            new
        };
        let sides = [claim.left, claim.right, claim.requires, claim.ensures];
        let [left, right, requires, ensures] = sides.map(|side| {
            let side = self.store.replace_unknowns(side, &mut rename);
            side.expect("different variables stay different")
        });
        Instance { left, right, requires, ensures, variables }
    }
}
