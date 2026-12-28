//! Asks about programs whose input isn't known, and makes Python's objects of the answers.

use super::term::Term;
use crate::known::{Content, Part};
use crate::language::{Language, Terms};
use crate::limits::{Limits, detached};
use ferrule_engine::Interrupted;
use ferrule_symbolic::{Asked, GaveUp, Options};
use ferrule_term::Store;
use pyo3::IntoPyObjectExt;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyTuple};
use std::path::PathBuf;
use std::sync::Arc;

/// How a question is answered, with the Z3 that comes with the package.
pub(crate) fn options(
    py: Python<'_>,
    limits: Option<Limits>,
    save_queries: Option<PathBuf>,
) -> PyResult<Options> {
    let solver = py.import("ferrule._solver")?.getattr("z3")?.call0()?.extract()?;
    Ok(Options { solver, limits: limits.unwrap_or_default().0, save_queries })
}

/// Asks about a program, unless the same was asked before. `question` says what is asked, with its
/// own arguments, and `answer` works on that.
pub(crate) fn ask<'py>(
    py: Python<'py>,
    program: &Term,
    question: impl Into<String>,
    options: Options,
    answer: impl FnOnce(&mut Asked, Interrupted) -> Result<Part, GaveUp> + Send,
) -> PyResult<Bound<'py, PyAny>> {
    let language = &program.terms.language;
    let (mut store, program) = program.copy();
    let (steps, memory) = (options.limits.steps, options.limits.memory);
    let content = Content { question: question.into(), steps, memory, program };
    // Whoever wants the queries needs them to be asked.
    if options.save_queries.is_none()
        && let Some(answer) = language.known().find(&content, &mut store)
    {
        return to_python(py, language, &store, answer);
    }
    let mut asked = Asked::new(language.engine(), store, program, options);
    let answer = detached(py, |interrupted| answer(&mut asked, interrupted))?;
    let timed_out = matches!(&answer, Err(why) if why.timed_out);
    let mut answer = answer.unwrap_or_else(|why| gave_up(why.reason, why.timed_out, Vec::new()));
    if let Part::Object(_, _, named) = &mut answer {
        named.push(("trusted", Part::texts(asked.trusted)));
    }
    if !timed_out {
        language.known().keep(&content, answer.clone(), &asked.store);
    }
    to_python(py, language, &asked.store, answer)
}

pub(crate) fn gave_up(reason: String, timed_out: bool, named: Vec<(&'static str, Part)>) -> Part {
    Part::Object("GaveUp", vec![Part::Text(reason), Part::Flag(timed_out)], named)
}

/// Makes Python's object of an answer. Its terms get a store of their own, so that nothing else of
/// the question is kept.
pub(crate) fn to_python<'py>(
    py: Python<'py>,
    language: &Arc<Language>,
    store: &Store,
    answer: Part,
) -> PyResult<Bound<'py, PyAny>> {
    let mut own = language.definition().new_store();
    let answer = answer.moved(store, &mut own);
    convert(py, &Terms::new(language, own), answer)
}

fn convert<'py>(py: Python<'py>, terms: &Arc<Terms>, part: Part) -> PyResult<Bound<'py, PyAny>> {
    match part {
        Part::None => Ok(py.None().into_bound(py)),
        Part::Flag(value) => value.into_bound_py_any(py),
        Part::Number(value) => value.into_bound_py_any(py),
        Part::Text(value) => value.into_bound_py_any(py),
        Part::Term(value) => Term::new(terms, value).into_bound_py_any(py),
        Part::Tuple(parts) => Ok(tuple(py, terms, parts)?.into_any()),
        Part::Dict(entries) => Ok(dict(py, terms, entries)?.into_any()),
        Part::Object(class, args, named) => {
            let class = py.import("ferrule._answers")?.getattr(class)?;
            let named = named.into_iter().map(|(name, part)| (Part::Text(name.to_owned()), part));
            class.call(tuple(py, terms, args)?, Some(&dict(py, terms, named)?))
        }
    }
}

fn dict<'py>(
    py: Python<'py>,
    terms: &Arc<Terms>,
    entries: impl IntoIterator<Item = (Part, Part)>,
) -> PyResult<Bound<'py, PyDict>> {
    let dict = PyDict::new(py);
    for (key, value) in entries {
        dict.set_item(convert(py, terms, key)?, convert(py, terms, value)?)?;
    }
    Ok(dict)
}

fn tuple<'py>(
    py: Python<'py>,
    terms: &Arc<Terms>,
    parts: Vec<Part>,
) -> PyResult<Bound<'py, PyTuple>> {
    let parts = parts.into_iter().map(|part| convert(py, terms, part));
    PyTuple::new(py, parts.collect::<PyResult<Vec<_>>>()?)
}

/// Gives a question its own type for the answers, so that the stubs say which ones there are.
macro_rules! answer_type {
    ($name:ident, $($class:literal),+) => {
        pub(crate) struct $name<'py>(pub(crate) Bound<'py, PyAny>);

        impl<'py> IntoPyObject<'py> for $name<'py> {
            type Target = PyAny;
            type Output = Bound<'py, PyAny>;
            type Error = PyErr;
            const OUTPUT_TYPE: pyo3::inspect::PyStaticExpr = {
                use pyo3::{type_hint_identifier, type_hint_union};
                type_hint_union!($(type_hint_identifier!("ferrule._answers", $class)),+)
            };

            fn into_pyobject(self, _: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
                Ok(self.0)
            }
        }
    };
}

pub(crate) use answer_type;
