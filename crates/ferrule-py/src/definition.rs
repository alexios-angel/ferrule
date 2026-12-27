//! Definitions and their constructors.

use crate::answers::{AlwaysAnswer, Question, Settings, SummaryAnswer, ValuesAnswer, ask};
use crate::builtin::{self, Target};
use crate::convert::Converter;
use crate::errors::{mistake, refusal};
use crate::language::{Language, Source, Terms};
use crate::prove::{ProofAnswers, prove_all};
use crate::question::{Given, Limits, Run, evaluate, run, search};
use crate::term::Term;
use ferrule_engine::{Engine, Reach, Refusal};
use ferrule_front::{Compiled, compile_with};
use ferrule_kore::SortKind;
use ferrule_term::{SortId, SymbolId};
use pyo3::exceptions::{PyAttributeError, PyValueError};
use pyo3::inspect::PyStaticExpr;
use pyo3::prelude::*;
use pyo3::types::PyTuple;
use pyo3::{type_hint_identifier, type_hint_subscript};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io;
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

impl Failure {
    fn raise(self, py: Python<'_>) -> PyErr {
        match self {
            Failure::Mistake(error) => mistake(py, error),
            Failure::Refusal(error) => refusal(py, error),
        }
    }
}

fn load(source: Source, syntax: Option<Compiled>) -> Result<Definition, Failure> {
    let language = Language::load(source, syntax, |source, syntax| {
        let (file, text) = &source.files[0];
        let kore = syntax.map_or(&text[..], Compiled::kore);
        let definition = ferrule_kore::Definition::from_kore(file, kore);
        Engine::new(definition.map_err(Failure::Mistake)?).map_err(Failure::Refusal)
    })?;
    Ok(Definition(language))
}

fn from_k(
    file: &str,
    text: &str,
    main: Option<String>,
    read: impl Fn(&str) -> io::Result<String>,
) -> Result<Definition, Failure> {
    let compiled = compile_with(file, text, main.as_deref(), read).map_err(Failure::Mistake)?;
    let source = Source { files: compiled.files().to_vec(), main };
    load(source, Some(compiled))
}

/// What it takes to load a definition again.
#[derive(IntoPyObject)]
enum Reload {
    Kore((String, String)),
    K((String, String, Option<String>, HashMap<String, String>)),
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
    /// Loads a definition that comes with Ferrule.
    ///
    /// `"pcode"` is Ghidra's p-code. `division` says what the processor does if it divides by zero,
    /// or the smallest number by -1: `"traps"`, or `"zero"` if it gives 0 and the smallest number.
    /// `conversion="smallest"` says that a float which is too large for an integer gives the smallest
    /// one, as on x86. Without them, a program that comes to such a place has no answer.
    /// `"tree"` is a syntax tree for a `language`: `"c"`, `"c-wrapv"`, `"cpp"`, `"rust"`, `"java"` or
    /// `"javascript"`. `pointer_size` is in bytes.
    #[staticmethod]
    #[pyo3(signature = (name, *, language = None, endian = "little", pointer_size = 8, division = None, conversion = None))]
    fn builtin(
        py: Python<'_>,
        name: &str,
        language: Option<&str>,
        endian: &str,
        pointer_size: u32,
        division: Option<&str>,
        conversion: Option<&str>,
    ) -> PyResult<Definition> {
        let target = Target { language, endian, pointer_size, division, conversion };
        let mut files = builtin::files(name, &target).map_err(PyValueError::new_err)?;
        let (file, text) = files.remove(0);
        Definition::from_k_text(py, &text, &file, None, Some(files.into_iter().collect()))
    }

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
        let source = Source { files: vec![(file.to_owned(), text.to_owned())], main: None };
        py.detach(|| load(source, None)).map_err(|failure| failure.raise(py))
    }

    /// Loads a definition from a `.k` file. `main` is its main module. Without it, that is the one
    /// with the name of the file in capitals.
    #[staticmethod]
    #[pyo3(signature = (path, main = None))]
    fn from_k(py: Python<'_>, path: PathBuf, main: Option<String>) -> PyResult<Definition> {
        let text = std::fs::read_to_string(&path)?;
        let file = path.to_string_lossy();
        py.detach(|| from_k(&file, &text, main, |name| std::fs::read_to_string(name)))
            .map_err(|failure| failure.raise(py))
    }

    /// Loads a definition from the text of a `.k` file. `file` is what errors call it, and `files`
    /// has the text of every file that it requires.
    #[staticmethod]
    #[pyo3(signature = (text, file = "<k>", main = None, files = None))]
    fn from_k_text(
        py: Python<'_>,
        text: &str,
        file: &str,
        main: Option<String>,
        files: Option<HashMap<String, String>>,
    ) -> PyResult<Definition> {
        let files = files.unwrap_or_default();
        let read = |name: &str| {
            let missing = || io::Error::new(io::ErrorKind::NotFound, "it isn't among the files");
            files.get(name).cloned().ok_or_else(missing)
        };
        py.detach(|| from_k(file, text, main, read)).map_err(|failure| failure.raise(py))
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

    /// Reads a program that is written in the language, or a piece of one that has this sort.
    #[pyo3(signature = (text, sort = None, *, file = "<program>"))]
    fn parse(&self, py: Python<'_>, text: &str, sort: Option<&str>, file: &str) -> PyResult<Term> {
        let parsed = py.detach(|| Some(self.0.syntax()?.parse(file, text, sort)));
        match parsed {
            Some(kore) => self.parse_kore(py, &kore.map_err(|error| mistake(py, error))?),
            None => Err(PyValueError::new_err(
                "this definition was loaded from KORE, which doesn't say how programs are written",
            )),
        }
    }

    /// Reads a term from KORE text.
    fn parse_kore(&self, py: Python<'_>, text: &str) -> PyResult<Term> {
        let terms = Terms::current(&self.0);
        let term = self.0.engine.definition().parse_term(&mut terms.lock(), "<kore>", text);
        let term = term.map_err(|error| mistake(py, error))?;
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
    /// `input` is what it can read from its standard input, or data for the `$INPUT` of the
    /// configuration. What it prints stays in the configuration, because a program can't touch the
    /// system.
    #[pyo3(signature = (program, input = None, *, depth = None, limits = None))]
    fn run(
        &self,
        program: &Bound<'_, PyAny>,
        input: Option<&Bound<'_, PyAny>>,
        depth: Option<u64>,
        limits: Option<Limits>,
    ) -> PyResult<Run> {
        let term = self.convert(program, None, "program")?;
        run(program.py(), &term, &self.given(input)?, depth, limits)
    }

    /// Follows every rule that fits, and gives every configuration in which the program can end,
    /// or that is `depth` steps away. It stops when it has found `endings` of them.
    #[pyo3(signature = (program, input = None, *, depth = None, endings = None, limits = None))]
    fn search(
        &self,
        program: &Bound<'_, PyAny>,
        input: Option<&Bound<'_, PyAny>>,
        depth: Option<u64>,
        endings: Option<usize>,
        limits: Option<Limits>,
    ) -> PyResult<Vec<Term>> {
        let term = self.convert(program, None, "program")?;
        let (depth, endings) = (depth.unwrap_or(u64::MAX), endings.unwrap_or(usize::MAX));
        search(program.py(), &term, &self.given(input)?, Reach { depth, endings }, limits)
    }

    /// Whether the result of a program is true, which means anything but 0, for every input for
    /// which it has one.
    ///
    /// `condition` is a place such as a varnode to look at instead of the result, if the definition
    /// has a `watch` for that. `save_queries` is a folder that gets every question to Z3.
    #[pyo3(signature = (program, condition = None, *, limits = None, save_queries = None))]
    fn always<'py>(
        &self,
        program: &Bound<'py, PyAny>,
        condition: Option<&Bound<'py, PyAny>>,
        limits: Option<Limits>,
        save_queries: Option<PathBuf>,
    ) -> PyResult<AlwaysAnswer<'py>> {
        let settings = Settings { limits, save_queries };
        self.ask(program, condition, Question::Always, &settings).map(AlwaysAnswer)
    }

    /// Every value that the result of a program can have, or that `target` can, such as the target
    /// of a jump. Gives up if there are more than `at_most`.
    #[pyo3(signature = (program, target = None, *, at_most = 64, limits = None, save_queries = None))]
    fn values<'py>(
        &self,
        program: &Bound<'py, PyAny>,
        target: Option<&Bound<'py, PyAny>>,
        at_most: usize,
        limits: Option<Limits>,
        save_queries: Option<PathBuf>,
    ) -> PyResult<ValuesAnswer<'py>> {
        let settings = Settings { limits, save_queries };
        self.ask(program, target, Question::Values(at_most), &settings).map(ValuesAnswer)
    }

    /// What a program works out from its arguments, registers and memory.
    #[pyo3(signature = (program, *, limits = None, save_queries = None))]
    fn summarize<'py>(
        &self,
        program: &Bound<'py, PyAny>,
        limits: Option<Limits>,
        save_queries: Option<PathBuf>,
    ) -> PyResult<SummaryAnswer<'py>> {
        let settings = Settings { limits, save_queries };
        self.ask(program, None, Question::Summarize, &settings).map(SummaryAnswer)
    }

    /// Tries to prove every claim of the definition, and gives the answer for each by its file and
    /// line. A claim with `[trusted]` has no answer. The limits are for each claim.
    #[pyo3(signature = (*, limits = None))]
    fn prove<'py>(&self, py: Python<'py>, limits: Option<Limits>) -> PyResult<ProofAnswers<'py>> {
        let settings = Settings { limits, save_queries: None };
        prove_all(py, &self.0, &settings)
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
        format!("<Definition {}>", self.0.source.files[0].0)
    }

    /// Lets `pickle` and `copy` load the definition again.
    fn __reduce__<'py>(slf: &Bound<'py, Self>) -> PyResult<(Bound<'py, PyAny>, Reload)> {
        let language = &slf.get().0;
        let Source { mut files, main } = language.source.clone();
        let (file, text) = files.remove(0);
        let (load, args) = match language.syntax() {
            None => ("from_kore_text", Reload::Kore((text, file))),
            Some(_) => ("from_k_text", Reload::K((text, file, main, files.into_iter().collect()))),
        };
        Ok((slf.get_type().getattr(load)?, args))
    }
}

impl Definition {
    /// Asks about a program, or about one place in it.
    fn ask<'py>(
        &self,
        program: &Bound<'py, PyAny>,
        place: Option<&Bound<'py, PyAny>>,
        question: Question,
        settings: &Settings,
    ) -> PyResult<Bound<'py, PyAny>> {
        let py = program.py();
        let term = match place {
            None => self.convert(program, None, "program")?,
            Some(place) => {
                self.convert(("watch", program, place).into_pyobject(py)?.as_any(), None, "data")?
            }
        };
        ask(py, &term, question, settings)
    }

    /// A str is what a program can read, and any other data is a term.
    fn given(&self, input: Option<&Bound<'_, PyAny>>) -> PyResult<Given> {
        let Some(input) = input else { return Ok(Given::Text(String::new())) };
        match input.extract() {
            Ok(text) => Ok(Given::Text(text)),
            Err(_) => Ok(Given::Term(self.convert(input, None, "input")?)),
        }
    }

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
