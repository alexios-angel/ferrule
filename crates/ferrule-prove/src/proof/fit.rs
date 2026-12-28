//! Compares a configuration with one side of a claim.

use super::ask::Truth;
use super::{GaveUp, Halt, Prover};
use crate::differences::differences;
use ferrule_term::{Store, TermId};
use std::collections::{HashMap, HashSet};

/// Whether a configuration is what one side of a claim describes.
pub(super) enum Fit {
    /// It is, if the variables that aren't numbers stand for these terms.
    Always(HashMap<TermId, TermId>),
    /// It is for the values for which this holds.
    Sometimes(TermId),
    Never,
}

impl Prover<'_, '_> {
    /// Finds values for the variables of a pattern so that it is this configuration, and proves that
    /// its condition holds then. Integers and Booleans aren't put into the pattern: from now on the
    /// path says what they are. The result says what the other variables stand for.
    pub(super) fn fit(
        &mut self,
        [pattern, condition]: [TermId; 2],
        variables: &HashSet<TermId>,
        configuration: TermId,
        place: &str,
    ) -> Result<Fit, GaveUp> {
        let known = self.numbers.path.len();
        let found = self.try_to_fit([pattern, condition], variables, configuration, place);
        let found = match found {
            Err(Halt::Stuck(why)) if why.timed_out => return Err(why),
            // Nobody can say whether it fits, so this isn't the way to go on.
            Err(_) => Fit::Never,
            Ok(found) => found,
        };
        if matches!(found, Fit::Never) {
            self.numbers.path.truncate(known);
        }
        Ok(found)
    }

    fn try_to_fit(
        &mut self,
        [pattern, condition]: [TermId; 2],
        variables: &HashSet<TermId>,
        configuration: TermId,
        place: &str,
    ) -> Result<Fit, Halt> {
        let pattern = self.evaluate(pattern)?;
        let mut bound = HashMap::new();
        let Some(pairs) = self.pairs(pattern, variables, configuration, &mut bound) else {
            return Ok(Fit::Never);
        };
        let mut wanted = self.stand_for(&pairs, variables);
        let Some(condition) = self.put_in(condition, &bound) else { return Ok(Fit::Never) };
        wanted.push(self.evaluate(condition)?);
        if let Truth::Always = self.holds(&wanted)? {
            return Ok(Fit::Always(bound));
        }
        self.note_missing(&wanted, place)?;
        let all = self.numbers.all(&mut self.store, &wanted);
        let opposite = self.numbers.not(&mut self.store, all);
        Ok(match self.holds(&[opposite])? {
            Truth::Always => Fit::Never,
            Truth::NotAlways | Truth::Unknown => Fit::Sometimes(all),
        })
    }

    /// The numbers that have to be equal for a pattern to fit. What its other variables stand for
    /// goes into `bound`. None, if it doesn't fit.
    fn pairs(
        &self,
        pattern: TermId,
        variables: &HashSet<TermId>,
        configuration: TermId,
        bound: &mut HashMap<TermId, TermId>,
    ) -> Option<Vec<(TermId, TermId)>> {
        let (store, sorts, definition) = (&self.store, self.numbers.sorts, self.definition());
        let mut bind = |variable, term| {
            let is_open = variables.contains(&variable) && sorts.of(store, variable).is_none();
            let [sort, wanted] = [term, variable].map(|term| definition.sort_of(store, term));
            let fits = is_open && definition.is_subsort(sort, wanted);
            fits && *bound.entry(variable).or_insert(term) == term
        };
        differences(store, sorts, pattern, configuration, &mut bind).ok()
    }

    /// Lets each variable stand for the first value that it meets. The result is what else has to
    /// be equal.
    fn stand_for(
        &mut self,
        pairs: &[(TermId, TermId)],
        variables: &HashSet<TermId>,
    ) -> Vec<TermId> {
        let mut wanted = Vec::new();
        let mut has_value = HashSet::new();
        for &(variable, value) in pairs {
            let equal = self.numbers.equal(&mut self.store, variable, value);
            let is_new = variables.contains(&variable) && has_value.insert(variable);
            if is_new { &mut self.numbers.path } else { &mut wanted }.push(equal);
        }
        wanted
    }

    /// Remembers the first of these conditions that isn't sure to hold.
    fn note_missing(&mut self, wanted: &[TermId], place: &str) -> Result<(), GaveUp> {
        for &condition in wanted {
            let why = match self.holds(&[condition])? {
                Truth::Always => continue,
                Truth::NotAlways => "this can be wrong",
                Truth::Unknown => "Z3 doesn't know whether this holds",
            };
            let condition = self.numbers.show(&self.store, condition);
            self.missing.get_or_insert(format!("{place}, but {why}: {condition}"));
        }
        Ok(())
    }

    /// Puts terms in the place of variables. Nothing, if two items of a set become the same.
    pub(super) fn put_in(
        &mut self,
        term: TermId,
        bound: &HashMap<TermId, TermId>,
    ) -> Option<TermId> {
        let mut new = |_: &mut Store, term| bound.get(&term).copied().unwrap_or(term);
        self.store.replace_unknowns(term, &mut new)
    }
}
