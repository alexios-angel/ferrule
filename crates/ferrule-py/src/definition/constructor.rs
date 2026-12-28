//! The constructors of a definition as Python objects.

use super::convert::Converter;
use super::term::Term;
use crate::language::{Language, Terms};
use ferrule_kore::Symbol;
use ferrule_term::SymbolId;
use pyo3::prelude::*;
use pyo3::types::PyTuple;
use std::sync::Arc;

/// A constructor or a function of a definition. Calling it makes a term.
#[pyclass(frozen, module = "ferrule")]
pub(crate) struct Constructor {
    pub(crate) language: Arc<Language>,
    pub(crate) symbol: SymbolId,
}

#[pymethods]
impl Constructor {
    /// The name that the definition gives it.
    #[getter]
    fn name(&self) -> String {
        self.language.engine().name(self.symbol).to_owned()
    }

    /// The sorts of its arguments.
    #[getter]
    fn sorts(&self) -> Vec<String> {
        self.declared().args.iter().map(|&sort| self.language.sort_name(sort)).collect()
    }

    /// The sort of the term that it makes.
    #[getter]
    fn sort(&self) -> String {
        self.language.sort_name(self.declared().result)
    }

    #[pyo3(signature = (*args: "object"))]
    fn __call__(&self, py: Python<'_>, args: &Bound<'_, PyTuple>) -> PyResult<Term> {
        let terms = &Terms::current(&self.language);
        let converter = Converter { terms, default: None };
        let name = |index| format!("{} argument {}", self.name(), index + 1);
        let term = converter.apply(self.symbol, args.iter(), 0, name);
        let term = term.map_err(|wrong| wrong.raise(py, ""))?;
        Ok(Term::new(terms, term))
    }

    fn __repr__(&self) -> String {
        format!("<Constructor {}({}) -> {}>", self.name(), self.sorts().join(", "), self.sort())
    }
}

impl Constructor {
    fn declared(&self) -> &Symbol {
        self.language.definition().symbol(self.symbol)
    }
}
