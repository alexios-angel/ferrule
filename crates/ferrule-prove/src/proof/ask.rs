//! Computes terms and asks Z3, and says in words what was missing.

use super::{GaveUp, Halt, Prover, State};
use ferrule_engine::{Limit, Limits, Stop, Unknowns};
use ferrule_smt::Reason;
use ferrule_term::{Store, TermId, View};
use std::time::{Duration, Instant};

/// How much work Z3 may do for one condition, in its own measure.
const SOLVER_STEPS: u64 = 4_000_000;

/// What Z3 says about a condition.
pub(super) enum Truth {
    Always,
    NotAlways,
    Unknown,
}

impl Prover<'_, '_> {
    /// Computes the functions in a term.
    pub(super) fn evaluate(&mut self, term: TermId) -> Result<TermId, Halt> {
        loop {
            let limits = self.limits()?;
            let found = self.engine.evaluate_unknown(
                &mut self.store,
                term,
                limits,
                &mut *self.interrupted,
                &mut self.numbers,
            );
            match found {
                Ok(found) => return Ok(found),
                Err(stop) => self.settle(stop)?,
            }
        }
    }

    /// Finds out what a computation has stopped for, if the path decides that.
    pub(super) fn settle(&mut self, stop: Stop) -> Result<(), Halt> {
        let condition = match stop {
            Stop::Limit(Limit::Time) => return Err(GaveUp::time().into()),
            Stop::Unknown(term)
                if self.numbers.sorts.of(&self.store, term)
                    == Some(self.numbers.sorts.booleans)
                    && self.numbers.decide(&self.store, term).is_none() =>
            {
                term
            }
            stop => return Err(GaveUp::because(self.explain_stop(stop)).into()),
        };
        let opposite = self.numbers.not(&mut self.store, condition);
        for fact in [condition, opposite] {
            if let Truth::Always = self.holds(&[fact])? {
                self.numbers.path.push(fact);
                return Ok(());
            }
        }
        Err(Halt::Depends(condition))
    }

    /// Whether all of these hold for every input that takes this path.
    pub(super) fn holds(&mut self, conditions: &[TermId]) -> Result<Truth, GaveUp> {
        let path = &self.numbers.path;
        if conditions.iter().all(|term| *term == TermId::TRUE || path.contains(term)) {
            return Ok(Truth::Always);
        }
        let question = self.numbers.question(&self.store, path, conditions);
        let time = self.time_left();
        let answer = self.solver.ask(&question, SOLVER_STEPS, time, &mut *self.interrupted);
        match answer {
            Ok(ferrule_smt::Answer::Never) => Ok(Truth::Always),
            Ok(ferrule_smt::Answer::Sometimes(_)) => Ok(Truth::NotAlways),
            Ok(ferrule_smt::Answer::Unknown(Reason::Time)) => Err(GaveUp::time()),
            Ok(ferrule_smt::Answer::Unknown(_)) => Ok(Truth::Unknown),
            Err(error) => {
                let reason = format!("Z3 can't be asked: {error}");
                // Without Z3, nothing else that is said about this configuration helps.
                self.missing = Some(reason.clone());
                Err(GaveUp::because(reason))
            }
        }
    }

    fn time_left(&self) -> Duration {
        self.deadline.map_or(Duration::MAX, |end| end.saturating_duration_since(Instant::now()))
    }

    pub(super) fn limits(&self) -> Result<Limits, GaveUp> {
        let time = self.time_left();
        if time.is_zero() { Err(GaveUp::time()) } else { Ok(Limits { time, ..self.limits }) }
    }

    pub(super) fn shown(&self, term: TermId) -> String {
        self.numbers.show(&self.store, term)
    }

    /// The term with what each unknown stands for, in K's words.
    fn readable(&mut self, term: TermId) -> TermId {
        let numbers = &self.numbers;
        let mut new =
            |store: &mut Store, term| match (numbers.sorts.of(store, term), store.view(term)) {
                (Some(sort), View::Unknown { .. }) => {
                    let text = numbers.show(store, term);
                    store.unknown(sort, &text, 0)
                }
                _ => term,
            };
        self.store.replace_unknowns(term, &mut new).unwrap_or(term)
    }

    fn explain_stop(&mut self, stop: Stop) -> String {
        let stop = match stop {
            Stop::Unknown(term) => Stop::Unknown(self.readable(term)),
            Stop::Undefined(term) => Stop::Undefined(self.readable(term)),
            stop => stop,
        };
        stop.explain(self.definition(), &self.store).to_string()
    }

    /// Says where it happened, and what was missing there.
    pub(super) fn explain(&mut self, state: &State, why: GaveUp) -> GaveUp {
        let configuration = Some(self.readable(state.configuration));
        let conditions = state.path.iter().map(|&condition| self.shown(condition)).collect();
        let missing = self.missing.take().filter(|_| !why.timed_out);
        GaveUp { configuration, conditions, reason: missing.unwrap_or(why.reason), ..why }
    }
}
