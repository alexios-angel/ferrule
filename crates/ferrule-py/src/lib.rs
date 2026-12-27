//! The Python package `ferrule`: handles to terms, and the questions that can be asked about them.
//!
//! All the work is done in the other crates. This one turns Python data into terms and reasons to
//! give up into exceptions, and lets other Python threads run in the meantime.

mod answers;
mod builtin;
mod convert;
mod definition;
mod errors;
mod language;
mod places;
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

    /// Runs the `ferrule` command with the arguments of this process, and gives its exit code.
    #[pyfunction]
    fn run_command(py: Python<'_>) -> PyResult<u8> {
        let args: Vec<OsString> = py.import("sys")?.getattr("argv")?.extract()?;
        Ok(py.detach(|| ferrule_cli::run(args)))
    }
}
