//! Raises the exceptions that `python/ferrule/_errors.py` defines.

use crate::language::Language;
use ferrule_engine::{Refusal, Stop};
use ferrule_kore::Error;
use ferrule_term::Store;
use pyo3::prelude::*;

/// Makes one of Ferrule's own exceptions, whose arguments are those of its Python class.
fn new<'py>(py: Python<'py>, class: &str, args: impl pyo3::call::PyCallArgs<'py>) -> PyErr {
    let error = py.import("ferrule._errors").and_then(|module| module.getattr(class)?.call1(args));
    error.map_or_else(|error| error, PyErr::from_value)
}

/// A mistake at a place in a text, which Python then prints with the line and a marker.
pub(crate) fn mistake(py: Python<'_>, error: Error, text: &str) -> PyErr {
    let line = text.lines().nth(error.line as usize - 1).unwrap_or_default().to_owned();
    new(py, "DefinitionError", (error.message, (error.file, error.line, error.column, line)))
}

/// A rule that Ferrule can't compile. The place is in the source that its author wrote.
pub(crate) fn refusal(py: Python<'_>, refusal: Refusal) -> PyErr {
    let place = (refusal.origin.file, refusal.origin.line, None::<u32>, None::<String>);
    new(py, "DefinitionError", (refusal.message, place))
}

/// The reason why a question has no answer.
pub(crate) fn stop(py: Python<'_>, stop: Stop, language: &Language, store: &Store) -> PyErr {
    let class = match stop {
        Stop::Limit(_) => "LimitError",
        Stop::Interrupted => unreachable!("the signal that has done it was raised already"),
        Stop::Undefined(_) => "UndefinedError",
        Stop::Unknown(_) => "UnknownError",
        Stop::Unsupported(_) => "UnsupportedError",
    };
    new(py, class, (stop.explain(language.engine.definition(), store).to_string(),))
}
