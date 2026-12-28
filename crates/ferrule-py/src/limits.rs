//! What a question may use, and Ctrl-C.

use ferrule_engine::Interrupted;
use pyo3::exceptions::PyValueError;
use pyo3::inspect::PyStaticExpr;
use pyo3::prelude::*;
use pyo3::type_hint_identifier;
use std::time::{Duration, Instant};

/// Ctrl-C is looked for this often. Looking means to wait for the interpreter.
const PATIENCE: Duration = Duration::from_millis(50);

/// `ferrule.Limits`.
#[derive(Default)]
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

/// Works on a question while other Python threads go on. Ctrl-C stops it.
pub(crate) fn detached<T: Send>(
    py: Python<'_>,
    question: impl FnOnce(Interrupted<'_>) -> T + Send,
) -> PyResult<T> {
    let mut next = Instant::now() + PATIENCE;
    // What the handler of a signal has raised, such as `KeyboardInterrupt`.
    let mut raised = None;
    let mut interrupted = || {
        if Instant::now() >= next {
            next = Instant::now() + PATIENCE;
            raised = Python::attach(|py| py.check_signals()).err();
        }
        raised.is_some()
    };
    let answer = py.detach(|| question(&mut interrupted));
    // This comes first, so that Ctrl-C is never lost, whatever else has happened.
    raised.map_or(Ok(answer), Err)
}
