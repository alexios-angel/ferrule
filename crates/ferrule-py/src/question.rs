//! Asks the engine something, while other Python threads go on.

use crate::errors::{refusal, stop};
use crate::language::{Language, Terms};
use crate::term::Term;
use ferrule_engine::{Input, Interrupted, Reach, SearchError};
use ferrule_term::{Store, TermId};
use pyo3::exceptions::PyValueError;
use pyo3::inspect::PyStaticExpr;
use pyo3::prelude::*;
use pyo3::type_hint_identifier;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Ctrl-C is looked for this often. Looking means to wait for the interpreter.
const PATIENCE: Duration = Duration::from_millis(50);

/// What is left in the store of an answer is cleaned up if it uses more bytes than this.
const LITTER: usize = 1 << 20;

/// `ferrule.Limits`.
pub(crate) struct Limits(pub(crate) ferrule_engine::Limits);

impl<'a, 'py> FromPyObject<'a, 'py> for Limits {
    type Error = PyErr;
    const INPUT_TYPE: PyStaticExpr = type_hint_identifier!("ferrule._limits", "Limits");

    fn extract(limits: Borrowed<'a, 'py, PyAny>) -> PyResult<Limits> {
        let steps: Option<u64> = limits.getattr("steps")?.extract()?;
        let seconds: Option<f64> = limits.getattr("seconds")?.extract()?;
        let time = match seconds.map(Duration::try_from_secs_f64) {
            None => Duration::MAX,
            Some(Ok(time)) => time,
            Some(Err(error)) => return Err(PyValueError::new_err(error.to_string())),
        };
        let memory = limits.getattr("memory")?.extract()?;
        Ok(Limits(ferrule_engine::Limits { steps: steps.unwrap_or(u64::MAX), time, memory }))
    }
}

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

/// Looks for Ctrl-C while a question is worked on.
pub(crate) struct Signals {
    next: Instant,
    /// What the handler of a signal has raised, such as `KeyboardInterrupt`.
    pub(crate) raised: Option<PyErr>,
}

impl Signals {
    pub(crate) fn new() -> Signals {
        Signals { next: Instant::now() + PATIENCE, raised: None }
    }

    /// Whether the question has to stop.
    pub(crate) fn stop(&mut self) -> bool {
        if Instant::now() < self.next {
            return false;
        }
        self.next = Instant::now() + PATIENCE;
        self.raised = Python::attach(|py| py.check_signals()).err();
        self.raised.is_some()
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
    let limits = limits.map_or(ferrule_engine::Limits::default(), |limits| limits.0);
    let mut signals = Signals::new();
    let answer = py.detach(|| question(store, limits, &mut || signals.stop()));
    // This comes first, so that Ctrl-C is never lost, whatever else has happened.
    if let Some(raised) = signals.raised {
        return Err(raised);
    }
    answer.map_err(|error| match error {
        SearchError::Refusal(error) => refusal(py, error),
        SearchError::Stop(reason) => stop(py, reason, language, store),
    })
}

/// Handles to the terms of an answer.
fn handles(language: &Arc<Language>, mut store: Store, mut answers: Vec<TermId>) -> Vec<Term> {
    if store.bytes_used() > LITTER {
        store.collect(0, &mut answers, &mut None);
    }
    let terms = Terms::new(language, store);
    answers.into_iter().map(|term| Term::new(&terms, term)).collect()
}

fn handle(language: &Arc<Language>, store: Store, answer: TermId) -> Term {
    handles(language, store, vec![answer]).pop().expect("there is one handle for each term")
}

pub(crate) fn evaluate(py: Python<'_>, term: &Term, limits: Option<Limits>) -> PyResult<Term> {
    let language = &term.terms.language;
    let mut store = language.store();
    let term = term.copy_to(&mut store);
    let value = ask(py, language, &mut store, limits, |store, limits, interrupted| {
        Ok(language.engine.evaluate(store, term, limits, interrupted)?)
    })?;
    Ok(handle(language, store, value))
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
    program.terms.language.engine.start(store, term, input).map_err(PyValueError::new_err)
}

pub(crate) fn run(
    py: Python<'_>,
    program: &Term,
    input: &Given,
    depth: Option<u64>,
    limits: Option<Limits>,
) -> PyResult<Run> {
    let language = &program.terms.language;
    let mut store = language.store();
    let start = start(program, input, &mut store)?;
    let depth = depth.unwrap_or(u64::MAX);
    let run = ask(py, language, &mut store, limits, |store, limits, interrupted| {
        Ok(language.engine.run(store, start, depth, limits, interrupted)?)
    })?;
    let term = Py::new(py, handle(language, store, run.term))?;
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
    let mut store = language.store();
    let start = start(program, input, &mut store)?;
    let ends = ask(py, language, &mut store, limits, |store, limits, interrupted| {
        language.engine.search(store, start, reach, limits, interrupted)
    })?;
    Ok(handles(language, store, ends))
}
