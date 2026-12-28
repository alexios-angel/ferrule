//! Runs programs, while other Python threads go on.

use super::term::Term;
use crate::errors::{refusal, stop};
use crate::language::Language;
use crate::limits::{Limits, detached};
use ferrule_engine::{Input, Interrupted, Reach, SearchError};
use ferrule_term::{Store, TermId};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

/// Where a run has ended.
#[pyclass(frozen, get_all, module = "ferrule")]
pub(crate) struct Run {
    /// The last configuration.
    term: Py<Term>,
    /// How many rewrite rules were applied to get there.
    steps: u64,
    /// Whether no rule fits the last configuration. If not, the run has only reached `depth`.
    finished: bool,
}

#[pymethods]
impl Run {
    #[classattr]
    fn __match_args__() -> (&'static str, &'static str, &'static str) {
        ("term", "steps", "finished")
    }

    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        let finished = if self.finished { "finished" } else { "not finished" };
        let term = self.term.bind(py).repr()?;
        Ok(format!("<Run {finished} after {} steps: {term}>", self.steps))
    }
}

/// Asks a question whose terms are in a store of its own, so that nothing is left behind.
fn ask<T: Send>(
    py: Python<'_>,
    language: &Language,
    store: &mut Store,
    limits: Option<Limits>,
    question: impl FnOnce(&mut Store, ferrule_engine::Limits, Interrupted) -> Result<T, SearchError>
    + Send,
) -> PyResult<T> {
    let limits = limits.unwrap_or_default().0;
    let answer = detached(py, |interrupted| question(store, limits, interrupted))?;
    answer.map_err(|error| match error {
        SearchError::Refusal(error) => refusal(py, error),
        SearchError::Stop(reason) => stop(py, reason, language.definition(), store),
    })
}

pub(crate) fn evaluate(py: Python<'_>, term: &Term, limits: Option<Limits>) -> PyResult<Term> {
    let language = &term.terms.language;
    let (mut store, term) = term.copy();
    let value = ask(py, language, &mut store, limits, |store, limits, interrupted| {
        Ok(language.engine().evaluate(store, term, limits, interrupted)?)
    })?;
    Ok(Term::keep(language, &store, vec![value]).remove(0))
}

/// What a program gets besides itself.
pub(crate) enum Given {
    Text(String),
    Term(Term),
}

fn start(program: &Term, input: &Given, store: &mut Store) -> PyResult<TermId> {
    let term = program.copy_to(store);
    let input = match input {
        Given::Text(text) => Input::Text(text),
        Given::Term(term) => Input::Term(term.copy_to(store)),
    };
    program.terms.language.engine().start(store, term, input).map_err(PyValueError::new_err)
}

pub(crate) fn run(
    py: Python<'_>,
    program: &Term,
    input: &Given,
    depth: Option<u64>,
    limits: Option<Limits>,
) -> PyResult<Run> {
    let language = &program.terms.language;
    let mut store = language.definition().new_store();
    let start = start(program, input, &mut store)?;
    let depth = depth.unwrap_or(u64::MAX);
    let run = ask(py, language, &mut store, limits, |store, limits, interrupted| {
        Ok(language.engine().run(store, start, depth, limits, interrupted)?)
    })?;
    let term = Py::new(py, Term::keep(language, &store, vec![run.term]).remove(0))?;
    Ok(Run { term, steps: run.steps, finished: run.finished })
}

pub(crate) fn search(
    py: Python<'_>,
    program: &Term,
    input: &Given,
    reach: Reach,
    limits: Option<Limits>,
) -> PyResult<Vec<Term>> {
    let language = &program.terms.language;
    let mut store = language.definition().new_store();
    let start = start(program, input, &mut store)?;
    let ends = ask(py, language, &mut store, limits, |store, limits, interrupted| {
        language.engine().search(store, start, reach, limits, interrupted)
    })?;
    Ok(Term::keep(language, &store, ends))
}
