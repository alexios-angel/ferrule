//! Questions about programs whose input isn't known, and their answers.

use crate::language::{Language, Terms};
use crate::question::{Limits, Signals};
use crate::term::Term;
use ferrule_symbolic::{Asked, Case, GaveUp, Options};
use ferrule_term::{Store, TermId};
use num_bigint::BigUint;
use pyo3::inspect::PyStaticExpr;
use pyo3::prelude::*;
use pyo3::types::{IntoPyDict, PyDict, PyTuple};
use pyo3::{type_hint_identifier, type_hint_union};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};

/// All answers are forgotten when they use this many bytes.
// ponytail: throw away only the oldest ones, if a decompiler ever asks that much of one definition.
const FULL: usize = 64 << 20;

/// What is asked.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Question {
    Always,
    /// With the most values that the answer may have.
    Values(usize),
    Summarize,
}

/// An answer. Its terms are in the store beside it.
#[derive(Clone)]
enum Answer {
    Always(ferrule_symbolic::Always),
    Values(Vec<(BigUint, TermId)>),
    Summary(Vec<Case>),
    GaveUp(GaveUp),
}

/// An answer, and the simplification rules that it trusts.
type Result = (Answer, Vec<String>);

/// The content of a question: what is asked, how many steps and bytes it may use, and the program.
/// The limit on time isn't in it, since an answer that the clock has cut short isn't kept.
type Content = (Question, u64, usize, TermId);

/// The answers that a definition has given. The same question gets the same one again.
#[derive(Default)]
pub(crate) struct Answers {
    store: Option<Store>,
    known: HashMap<Content, Result>,
}

impl Answer {
    fn terms(&mut self) -> Vec<&mut TermId> {
        match self {
            Answer::Always(ferrule_symbolic::Always::No(input)) => vec![input],
            Answer::Values(inputs) => inputs.iter_mut().map(|(_, input)| input).collect(),
            _ => Vec::new(),
        }
    }

    /// The same answer with its terms in another store.
    fn moved(mut self, from: &Store, to: &mut Store) -> Answer {
        for term in self.terms() {
            let mut one = [*term];
            to.import(from, &mut one);
            *term = one[0];
        }
        self
    }
}

impl Answers {
    /// The store for the questions and answers, which is emptied when it is full.
    fn store(&mut self, language: &Language) -> &mut Store {
        if self.store.as_ref().is_some_and(|store| store.bytes_used() > FULL) {
            *self = Answers::default();
        }
        self.store.get_or_insert_with(|| language.store())
    }
}

/// How a question is asked.
pub(crate) struct Settings {
    pub(crate) limits: Option<Limits>,
    pub(crate) save_queries: Option<PathBuf>,
}

impl Settings {
    pub(crate) fn options<'a>(&'a self, solver: &'a Path) -> Options<'a> {
        let limits = self.limits.as_ref().map_or_else(Default::default, |limits| limits.0);
        Options { solver, limits, save_queries: self.save_queries.as_deref() }
    }

    fn content(&self, question: Question, program: TermId) -> Content {
        let limits = self.options(Path::new("")).limits;
        (question, limits.steps, limits.memory, program)
    }
}

/// The Z3 to ask.
pub(crate) fn solver(py: Python<'_>) -> PyResult<PathBuf> {
    py.import("ferrule._solver")?.getattr("z3")?.call0()?.extract()
}

/// Asks a question about a program, unless it was asked before.
pub(crate) fn ask<'py>(
    py: Python<'py>,
    program: &Term,
    question: Question,
    settings: &Settings,
) -> PyResult<Bound<'py, PyAny>> {
    let language = &program.terms.language;
    let content = |term| settings.content(question, term);
    // Whoever wants the queries needs them to be asked.
    let known = settings.save_queries.is_none().then(|| find(language, program, content)).flatten();
    if let Some((store, result)) = known {
        return to_python(py, language, store, result);
    }
    let solver = solver(py)?;
    let options = settings.options(&solver);
    let mut store = language.store();
    let program = program.copy_to(&mut store);
    let asked = Asked { engine: &language.engine, store, program, options, trusted: Vec::new() };
    let mut signals = Signals::new();
    let (store, result) = py.detach(|| answer(asked, question, &mut || signals.stop()));
    if let Some(raised) = signals.raised {
        return Err(raised);
    }
    keep(language, content(program), &store, &result);
    to_python(py, language, store, result)
}

/// An answer that was given before, and a store with its terms.
fn find(
    language: &Language,
    program: &Term,
    content: impl Fn(TermId) -> Content,
) -> Option<(Store, Result)> {
    let mut answers = language.answers.lock().unwrap_or_else(PoisonError::into_inner);
    let program = program.copy_to(answers.store(language));
    let (answer, trusted) = answers.known.get(&content(program))?.clone();
    let mut store = language.store();
    let answer = answer.moved(answers.store(language), &mut store);
    Some((store, (answer, trusted)))
}

fn answer(
    mut asked: Asked,
    question: Question,
    interrupted: ferrule_engine::Interrupted,
) -> (Store, Result) {
    let answer = match question {
        Question::Always => asked.always(interrupted).map(Answer::Always),
        Question::Values(most) => asked
            .values(most, interrupted)
            .map(|inputs| Answer::Values(inputs.into_iter().collect())),
        Question::Summarize => asked.summarize(interrupted).map(Answer::Summary),
    };
    (asked.store, (answer.unwrap_or_else(Answer::GaveUp), asked.trusted))
}

/// Remembers an answer that will always be the same.
fn keep(language: &Language, content: Content, store: &Store, (answer, trusted): &Result) {
    if matches!(answer, Answer::GaveUp(why) if why.timed_out) {
        return;
    }
    let mut answers = language.answers.lock().unwrap_or_else(PoisonError::into_inner);
    let own = answers.store(language);
    let mut program = [content.3];
    own.import(store, &mut program);
    let answer = answer.clone().moved(store, own);
    let content = (content.0, content.1, content.2, program[0]);
    answers.known.insert(content, (answer, trusted.clone()));
}

/// The simplification rules that an answer trusts, as a named argument.
pub(crate) fn trusting(
    py: Python<'_>,
    rules: impl IntoIterator<Item = String>,
) -> PyResult<Bound<'_, PyDict>> {
    let named = PyDict::new(py);
    named.set_item("trusted", PyTuple::new(py, rules.into_iter().collect::<Vec<_>>())?)?;
    Ok(named)
}

/// Makes an answer of one of the classes in `python/ferrule/_answers.py`.
fn to_python<'py>(
    py: Python<'py>,
    language: &Arc<Language>,
    store: Store,
    (answer, trusted): Result,
) -> PyResult<Bound<'py, PyAny>> {
    let terms = Terms::new(language, store);
    let term = |id| Term::new(&terms, id);
    let class = |name: &str| py.import("ferrule._answers")?.getattr(name);
    let (class, args) = match answer {
        Answer::Always(ferrule_symbolic::Always::Yes) => (class("Always")?, PyTuple::empty(py)),
        Answer::Always(ferrule_symbolic::Always::No(input)) => {
            (class("NotAlways")?, (term(input),).into_pyobject(py)?)
        }
        Answer::Values(inputs) => {
            let inputs: Vec<_> = inputs.into_iter().map(|(value, id)| (value, term(id))).collect();
            (class("Values")?, (inputs.into_py_dict(py)?,).into_pyobject(py)?)
        }
        Answer::Summary(cases) => {
            (class("Summary")?, (cases_to_python(&class("Case")?, cases)?,).into_pyobject(py)?)
        }
        Answer::GaveUp(why) => (class("GaveUp")?, (why.reason, why.timed_out).into_pyobject(py)?),
    };
    class.call(args, Some(&trusting(py, trusted)?))
}

fn cases_to_python<'py>(
    class: &Bound<'py, PyAny>,
    cases: Vec<Case>,
) -> PyResult<Bound<'py, PyTuple>> {
    let to_python = |case: Case| {
        let calls = PyTuple::new(class.py(), case.calls)?;
        class.call1((case.when, case.end, calls, case.writes))
    };
    let cases = cases.into_iter().map(to_python).collect::<PyResult<Vec<_>>>()?;
    PyTuple::new(class.py(), cases)
}

/// Gives each question its own type, so that the stubs say which answers there are.
macro_rules! answer_type {
    ($name:ident, $($class:literal),+) => {
        pub(crate) struct $name<'py>(pub(crate) Bound<'py, PyAny>);

        impl<'py> IntoPyObject<'py> for $name<'py> {
            type Target = PyAny;
            type Output = Bound<'py, PyAny>;
            type Error = PyErr;
            const OUTPUT_TYPE: PyStaticExpr =
                type_hint_union!($(type_hint_identifier!("ferrule._answers", $class)),+);

            fn into_pyobject(self, _: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
                Ok(self.0)
            }
        }
    };
}

pub(crate) use answer_type;

answer_type!(AlwaysAnswer, "Always", "NotAlways", "GaveUp");
answer_type!(ValuesAnswer, "Values", "GaveUp");
answer_type!(SummaryAnswer, "Summary", "GaveUp");
