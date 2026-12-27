//! The Python package `ferrule`: handles to terms, and the questions that can be asked about them.
//!
//! All the work is done in the other crates. This one turns Python data into terms and reasons to
//! give up into exceptions, and lets other Python threads run in the meantime.

mod answers;
mod builtin;
mod check;
mod convert;
mod definition;
mod errors;
mod language;
mod places;
mod prove;
mod question;
mod term;

/// The part of Ferrule that is written in Rust.
#[pyo3::pymodule]
mod _native {
    use pyo3::prelude::*;
    use std::ffi::OsString;

    #[pymodule_export]
    use super::definition::{Constructor, Definition};
    #[pymodule_export]
    use super::question::Run;
    #[pymodule_export]
    use super::term::Term;

    use super::answers::Settings;
    use super::check::{CheckAnswer, Hint};
    use super::question::Limits;
    use std::path::PathBuf;

    /// Whether two programs mean the same. `ferrule.equivalent` remembers its answers.
    // In Python, each of them has a name.
    #[allow(clippy::too_many_arguments)]
    #[pyfunction]
    #[pyo3(signature = (original, proposed, *, hints, private_frame, null_unmapped, limits, save_queries))]
    fn compare<'py>(
        py: Python<'py>,
        original: &Term,
        proposed: &Term,
        hints: Vec<Hint>,
        private_frame: bool,
        null_unmapped: bool,
        limits: Option<Limits>,
        save_queries: Option<PathBuf>,
    ) -> PyResult<CheckAnswer<'py>> {
        let facts = ferrule_check::Facts { private_frame, null_unmapped };
        let settings = Settings { limits, save_queries };
        super::check::compare(py, [original, proposed], &hints, facts, &settings).map(CheckAnswer)
    }

    /// Whether a rewrite rule is right. `ferrule.check_rule` remembers its answers.
    #[pyfunction]
    #[pyo3(signature = (rule, *, limits, save_queries))]
    fn check<'py>(
        py: Python<'py>,
        rule: &Term,
        limits: Option<Limits>,
        save_queries: Option<PathBuf>,
    ) -> PyResult<CheckAnswer<'py>> {
        super::check::check(py, rule, &Settings { limits, save_queries }).map(CheckAnswer)
    }

    /// Runs the `ferrule` command with the arguments of this process, and gives its exit code.
    #[pyfunction]
    fn run_command(py: Python<'_>) -> PyResult<u8> {
        let args: Vec<OsString> = py.import("sys")?.getattr("argv")?.extract()?;
        Ok(py.detach(|| ferrule_cli::run(args)))
    }
}
