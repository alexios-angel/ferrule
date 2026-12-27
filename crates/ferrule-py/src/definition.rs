//! Definitions and their constructors.

use crate::convert::Converter;
use crate::errors::{mistake, refusal};
use crate::language::{Language, Terms};
use crate::question::{Limits, Run, evaluate, run, search};
use crate::term::Term;
use ferrule_engine::{Engine, Reach, Refusal};
use ferrule_kore::SortKind;
use ferrule_term::{SortId, SymbolId};
use pyo3::exceptions::{PyAttributeError, PyValueError};
use pyo3::inspect::PyStaticExpr;
use pyo3::prelude::*;
use pyo3::types::PyTuple;
use pyo3::{type_hint_identifier, type_hint_subscript};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

/// A language: its sorts, symbols and rules, compiled and ready to run.
///
/// Its constructors are attributes, so `language.INT_ADD(out, a, b)` makes a term.
#[pyclass(frozen, eq, hash, module = "ferrule")]
#[derive(Clone)]
pub(crate) struct Definition(pub(crate) Arc<Language>);

impl PartialEq for Definition {
    fn eq(&self, other: &Definition) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Hash for Definition {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

/// Why a definition can't be loaded.
enum Failure {
    Mistake(ferrule_kore::Error),
    Refusal(Refusal),
}

fn compile(file: &str, text: &str) -> Result<Engine, Failure> {
    let definition = ferrule_kore::Definition::from_kore(file, text).map_err(Failure::Mistake)?;
    Engine::new(definition).map_err(Failure::Refusal)
}

/// The function that `default=` takes.
struct Default<'py>(Bound<'py, PyAny>);

impl<'a, 'py> FromPyObject<'a, 'py> for Default<'py> {
    type Error = PyErr;
    const INPUT_TYPE: PyStaticExpr = type_hint_subscript!(
        type_hint_identifier!("collections.abc", "Callable"),
        PyStaticExpr::List { elts: &[type_hint_identifier!("typing", "Any")] },
        type_hint_identifier!("builtins", "object")
    );

    fn extract(data: Borrowed<'a, 'py, PyAny>) -> PyResult<Default<'py>> {
        Ok(Default(data.to_owned()))
    }
}

#[pymethods]
impl Definition {
    /// Loads a definition that the K framework has compiled: the file `definition.kore` in the
    /// folder that `kompile` writes.
    #[staticmethod]
    fn from_kore(py: Python<'_>, path: PathBuf) -> PyResult<Definition> {
        let text = std::fs::read_to_string(&path)?;
        Definition::from_kore_text(py, &text, &path.to_string_lossy())
    }

    /// Loads a definition from KORE text. `file` is what errors call it.
    #[staticmethod]
    #[pyo3(signature = (text, file = "<kore>"))]
    fn from_kore_text(py: Python<'_>, text: &str, file: &str) -> PyResult<Definition> {
        let loaded = py.detach(|| Language::load(file, text, || compile(file, text)));
        match loaded {
            Ok(language) => Ok(Definition(language)),
            Err(Failure::Mistake(error)) => Err(mistake(py, error, text)),
            Err(Failure::Refusal(error)) => Err(refusal(py, error)),
        }
    }

    /// Turns Python data into a term.
    ///
    /// A tuple is a constructor's name and its arguments. An int, bool, str or bytes is a value,
    /// and a list, set or dict is a collection. A str is a word of the language, such as an
    /// identifier, where a string can't be. `default` turns objects of your own classes into such
    /// data, as in `json.dumps`.
    #[pyo3(signature = (data, *, default = None))]
    fn term<'py>(&self, data: &Bound<'py, PyAny>, default: Option<Default<'py>>) -> PyResult<Term> {
        self.convert(data, default, "data")
    }

    /// Makes a word of the language, for a place where a str could be more than one thing.
    fn token(&self, sort: &str, text: &str) -> PyResult<Term> {
        let definition = self.0.engine.definition();
        let mut sorts = (0..).map(SortId).take(definition.sorts.len());
        match sorts.find(|&id| self.0.sort_name(id) == sort) {
            Some(id) if definition.sort(id).kind == SortKind::Words => {
                let terms = Terms::current(&self.0);
                let term = terms.lock().token(id, text);
                Ok(Term::new(&terms, term))
            }
            Some(_) => Err(PyValueError::new_err(format!("the sort {sort} has no words"))),
            None => Err(PyValueError::new_err(format!("there is no sort {sort}"))),
        }
    }

    /// Reads a term from KORE text.
    fn parse_kore(&self, py: Python<'_>, text: &str) -> PyResult<Term> {
        let terms = Terms::current(&self.0);
        let term = self.0.engine.definition().parse_term(&mut terms.lock(), "<kore>", text);
        let term = term.map_err(|error| mistake(py, error, text))?;
        Ok(Term::new(&terms, term))
    }

    /// Computes the functions in a term.
    #[pyo3(signature = (term, *, limits = None))]
    fn evaluate(&self, term: &Bound<'_, PyAny>, limits: Option<Limits>) -> PyResult<Term> {
        evaluate(term.py(), &self.convert(term, None, "term")?, limits)
    }

    /// Runs a program until no rule fits, or for `depth` steps.
    ///
    /// The program can also be a whole configuration, such as the last one of an earlier run.
    /// `input` is what it can read from its standard input. What it prints stays in the
    /// configuration, because a program can't touch the system.
    #[pyo3(signature = (program, input = "", *, depth = None, limits = None))]
    fn run(
        &self,
        program: &Bound<'_, PyAny>,
        input: &str,
        depth: Option<u64>,
        limits: Option<Limits>,
    ) -> PyResult<Run> {
        let term = self.convert(program, None, "program")?;
        run(program.py(), &term, input, depth, limits)
    }

    /// Follows every rule that fits, and gives every configuration in which the program can end,
    /// or that is `depth` steps away. It stops when it has found `endings` of them.
    #[pyo3(signature = (program, input = "", *, depth = None, endings = None, limits = None))]
    fn search(
        &self,
        program: &Bound<'_, PyAny>,
        input: &str,
        depth: Option<u64>,
        endings: Option<usize>,
        limits: Option<Limits>,
    ) -> PyResult<Vec<Term>> {
        let term = self.convert(program, None, "program")?;
        let (depth, endings) = (depth.unwrap_or(u64::MAX), endings.unwrap_or(usize::MAX));
        search(program.py(), &term, input, Reach { depth, endings }, limits)
    }

    fn __getattr__(&self, name: &str) -> PyResult<Constructor> {
        let symbol = self.0.find(name).map_err(PyAttributeError::new_err)?;
        Ok(Constructor { language: Arc::clone(&self.0), symbol })
    }

    fn __dir__<'py>(slf: &Bound<'py, Self>) -> PyResult<Vec<String>> {
        let mut names: Vec<String> = slf.get_type().dir()?.extract()?;
        names.extend(slf.get().0.names().map(str::to_owned));
        Ok(names)
    }

    fn __repr__(&self) -> String {
        format!("<Definition {}>", self.0.file)
    }

    /// Lets `pickle` and `copy` load the definition again.
    fn __reduce__<'py>(slf: &Bound<'py, Self>) -> PyResult<(Bound<'py, PyAny>, (String, String))> {
        let language = &slf.get().0;
        let load = slf.get_type().getattr("from_kore_text")?;
        Ok((load, (language.text.clone(), language.file.clone())))
    }
}

impl Definition {
    /// `root` is what errors call the data.
    fn convert<'py>(
        &self,
        data: &Bound<'py, PyAny>,
        default: Option<Default<'py>>,
        root: &str,
    ) -> PyResult<Term> {
        let terms = &Terms::current(&self.0);
        let converter = Converter { terms, default: default.map(|default| default.0) };
        let term =
            converter.convert(data, None, 0).map_err(|wrong| wrong.raise(data.py(), root))?;
        Ok(Term::new(terms, term))
    }
}

/// A constructor or a function of a definition. Calling it makes a term.
#[pyclass(frozen, module = "ferrule")]
pub(crate) struct Constructor {
    language: Arc<Language>,
    symbol: SymbolId,
}

#[pymethods]
impl Constructor {
    /// The name that the definition gives it.
    #[getter]
    fn name(&self) -> String {
        ferrule_kore::readable(&self.declared().name)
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
    fn declared(&self) -> &ferrule_kore::Symbol {
        self.language.engine.definition().symbol(self.symbol)
    }
}
