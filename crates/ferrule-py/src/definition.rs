//! The class of definitions, with every question that can be asked about a program.

pub(crate) mod answers;
pub(crate) mod check;
mod constructor;
mod convert;
mod prove;
mod run;
mod term;

pub(crate) use constructor::Constructor;
pub(crate) use run::Run;
pub(crate) use term::Term;

use crate::errors::{mistake, unusable};
use crate::known::Part;
use crate::language::{Language, Source, Terms};
use crate::limits::Limits;
use answers::{answer_type, ask, options};
use convert::Converter;
use ferrule_engine::Reach;
use ferrule_front::Compiled;
use ferrule_kore::SortKind;
use ferrule_language::{Error, Target, compile};
use ferrule_symbolic::{Always, Case};
use ferrule_term::SortId;
use prove::{ProofAnswers, prove_all};
use pyo3::exceptions::{PyAttributeError, PyValueError};
use pyo3::inspect::PyStaticExpr;
use pyo3::prelude::*;
use pyo3::types::PyString;
use pyo3::{type_hint_identifier, type_hint_subscript};
use run::{Given, evaluate, run, search};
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

/// The definition of a `.k` file that was read.
fn load(syntax: Compiled, main: Option<String>) -> Result<Definition, Error> {
    let source = Source { files: syntax.files().to_vec(), main };
    Language::load(source, Some(syntax)).map(Definition)
}

/// What it takes to load a definition again.
#[derive(IntoPyObject)]
enum Reload {
    Kore((String, String)),
    K((String, String, Option<String>, HashMap<String, String>)),
}

answer_type!(AlwaysAnswer, "Always", "NotAlways", "GaveUp");
answer_type!(ValuesAnswer, "Values", "GaveUp");
answer_type!(SummaryAnswer, "Summary", "GaveUp");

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
    /// `"tree"` is a syntax tree for a `language`, such as `"c"`, `"c-wrapv"` or `"rust"`. An unknown
    /// one is refused with a list of all. `pointer_size` is in bytes.
    ///
    /// >>> java = Definition.builtin("tree", language="java")
    /// >>> pcode = Definition.builtin("pcode", endian="big", pointer_size=4)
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
        let definition = py.detach(|| load(ferrule_language::builtin(name, &target)?, None));
        definition.map_err(|error| unusable(py, error))
    }

    /// Loads a definition that the K framework has compiled: the file `definition.kore` in the
    /// folder that `kompile` writes.
    ///
    /// >>> kool = Definition.from_kore("tests/k/kool/definition.kore")
    #[staticmethod]
    fn from_kore(py: Python<'_>, path: PathBuf) -> PyResult<Definition> {
        let text = std::fs::read_to_string(&path)?;
        Definition::from_kore_text(py, &text, &path.to_string_lossy())
    }

    /// Loads a definition from KORE text. `file` is what errors call it.
    ///
    /// >>> lamp = Definition.from_kore_text(r"""[]
    /// ... module LAMP
    /// ...   sort Lamp{} []
    /// ...   symbol on{}() : Lamp{} [constructor{}()]
    /// ... endmodule []""")
    /// >>> lamp.on()
    /// <Term on{}()>
    #[staticmethod]
    #[pyo3(signature = (text, file = "<kore>"))]
    fn from_kore_text(py: Python<'_>, text: &str, file: &str) -> PyResult<Definition> {
        let source = Source { files: vec![(file.to_owned(), text.to_owned())], main: None };
        let language = py.detach(|| Language::load(source, None));
        language.map(Definition).map_err(|error| unusable(py, error))
    }

    /// Loads a definition from a `.k` file. `main` is its main module. Without it, that is the one
    /// with the name of the file in capitals. Files that it requires are looked for beside it, and
    /// then among those that come with Ferrule, such as `observe.k`.
    ///
    /// >>> robot = Definition.from_k("examples/robot.k")
    /// >>> robot.parse("go 3; turn; go 1")
    /// <Term go 3; turn; go 1>
    #[staticmethod]
    #[pyo3(signature = (path, main = None))]
    fn from_k(py: Python<'_>, path: PathBuf, main: Option<String>) -> PyResult<Definition> {
        let text = std::fs::read_to_string(&path)?;
        let file = path.to_string_lossy();
        let read = |path: &str| std::fs::read_to_string(path);
        let definition = py.detach(|| load(compile(&file, &text, main.as_deref(), read)?, main));
        definition.map_err(|error| unusable(py, error))
    }

    /// Loads a definition from the text of a `.k` file. `file` is what errors call it, and `files`
    /// has the text of every file that it requires.
    ///
    /// >>> lamp = Definition.from_k_text("""
    /// ... module LAMP
    /// ...   syntax Lamp ::= "on" | "off"
    /// ...   rule on => off
    /// ... endmodule""", "lamp.k")
    /// >>> lamp.run(lamp.parse("on")).term.findall("<k>")
    /// [<Term <k> off </k>>]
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
        let definition = py.detach(|| load(compile(file, text, main.as_deref(), read)?, main));
        definition.map_err(|error| unusable(py, error))
    }

    /// Turns Python data into a term.
    ///
    /// A tuple is a constructor's name and its arguments. An int, bool, str or bytes is a value,
    /// and a list, set or dict is a collection. A str is a word of the language, such as an
    /// identifier, where a string can't be. `default` turns objects of your own classes into such
    /// data, as in `json.dumps`.
    ///
    /// >>> pcode = Definition.builtin("pcode")
    /// >>> pcode.term(("INT_ADD", ("register", 0, 4), ("register", 8, 4), ("const", 1, 4)))
    /// <Term INT_ADD(register(0, 4), register(8, 4), const(1, 4))>
    #[pyo3(signature = (data, *, default = None))]
    fn term<'py>(&self, data: &Bound<'py, PyAny>, default: Option<Default<'py>>) -> PyResult<Term> {
        self.convert(data, None, default, "data")
    }

    /// Makes a word of the language, for a place where a str could be more than one thing.
    ///
    /// >>> c = Definition.builtin("tree", language="c")
    /// >>> c.token("Id", "count")
    /// <Term count>
    fn token(&self, sort: &str, text: &str) -> PyResult<Term> {
        let definition = self.0.definition();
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
    ///
    /// >>> c = Definition.builtin("tree", language="c")
    /// >>> c.parse("a + b * 2", "Exp").args
    /// (<Term a>, <Term b * 2>)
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
    ///
    /// >>> robot = Definition.from_k("examples/robot.k")
    /// >>> robot.parse_kore(robot.parse("go 3; turn").to_kore())
    /// <Term go 3; turn>
    fn parse_kore(&self, py: Python<'_>, text: &str) -> PyResult<Term> {
        let terms = Terms::current(&self.0);
        let term = self.0.definition().parse_term(&mut terms.lock(), "<kore>", text);
        let term = term.map_err(|error| mistake(py, error))?;
        Ok(Term::new(&terms, term))
    }

    /// Computes the functions in a term.
    ///
    /// >>> robot = Definition.from_k("examples/robot.k")
    /// >>> robot.evaluate(("_+Int_", 2, 3))
    /// <Term 5>
    #[pyo3(signature = (term, *, limits = None))]
    fn evaluate(&self, term: &Bound<'_, PyAny>, limits: Option<Limits>) -> PyResult<Term> {
        evaluate(term.py(), &self.convert(term, None, None, "term")?, limits)
    }

    /// Runs a program until no rule fits, or for `depth` steps.
    ///
    /// The program can also be a whole configuration, such as the last one of an earlier run.
    /// `input` is what it can read from its standard input, or data for the `$INPUT` of the
    /// configuration. What it prints stays in the configuration, because a program can't touch the
    /// system.
    ///
    /// >>> robot = Definition.from_k("examples/robot.k")
    /// >>> run = robot.run(robot.parse("go 3; turn; go 1"))
    /// >>> run.steps, run.term.findall("<at>")
    /// (3, [<Term <at> 2 </at>>])
    #[pyo3(signature = (program, input = None, *, depth = None, limits = None))]
    fn run(
        &self,
        program: &Bound<'_, PyAny>,
        input: Option<&Bound<'_, PyAny>>,
        depth: Option<u64>,
        limits: Option<Limits>,
    ) -> PyResult<Run> {
        let term = self.program(program)?;
        run(program.py(), &term, &self.given(input)?, depth, limits)
    }

    /// Follows every rule that fits, and gives every configuration in which the program can end,
    /// or that is `depth` steps away. It stops when it has found `endings` of them.
    ///
    /// >>> coin = Definition.from_k_text("""
    /// ... module COIN
    /// ...   syntax Coin ::= "throw" | "heads" | "tails"
    /// ...   rule throw => heads
    /// ...   rule throw => tails
    /// ... endmodule""", "coin.k")
    /// >>> [end.findall("<k>") for end in coin.search(coin.parse("throw"))]
    /// [[<Term <k> heads </k>>], [<Term <k> tails </k>>]]
    #[pyo3(signature = (program, input = None, *, depth = None, endings = None, limits = None))]
    fn search(
        &self,
        program: &Bound<'_, PyAny>,
        input: Option<&Bound<'_, PyAny>>,
        depth: Option<u64>,
        endings: Option<usize>,
        limits: Option<Limits>,
    ) -> PyResult<Vec<Term>> {
        let term = self.program(program)?;
        let (depth, endings) = (depth.unwrap_or(u64::MAX), endings.unwrap_or(usize::MAX));
        search(program.py(), &term, &self.given(input)?, Reach { depth, endings }, limits)
    }

    /// Whether the result of a program is true, which means anything but 0, for every input for
    /// which it has one.
    ///
    /// `condition` is a place such as a varnode to look at instead of the result, if the definition
    /// has a `watch` for that. `save_queries` is a folder that gets every question to Z3.
    ///
    /// >>> c = Definition.builtin("tree", language="c")
    /// >>> c.always(c.parse("bool f(uint32 a) { return a * (a + 1) % 2 == 0; }"))
    /// Always()
    #[pyo3(signature = (program, condition = None, *, limits = None, save_queries = None))]
    fn always<'py>(
        &self,
        py: Python<'py>,
        program: &Bound<'py, PyAny>,
        condition: Option<&Bound<'py, PyAny>>,
        limits: Option<Limits>,
        save_queries: Option<PathBuf>,
    ) -> PyResult<AlwaysAnswer<'py>> {
        let program = self.at(program, condition)?;
        let options = options(py, limits, save_queries)?;
        let answer = ask(py, &program, "always", options, |asked, interrupted| {
            Ok(match asked.always(interrupted)? {
                Always::Yes => Part::object("Always", []),
                Always::No(input) => Part::object("NotAlways", [Part::Term(input)]),
            })
        });
        answer.map(AlwaysAnswer)
    }

    /// Every value that the result of a program can have, or that `target` can, such as the target
    /// of a jump. Gives up if there are more than `at_most`.
    ///
    /// >>> c = Definition.builtin("tree", language="c")
    /// >>> answer = c.values(c.parse("uint32 f(uint32 a) { return a % 3 * 8; }"))
    /// >>> list(answer.inputs)
    /// [0, 8, 16]
    #[pyo3(signature = (program, target = None, *, at_most = 64, limits = None, save_queries = None))]
    fn values<'py>(
        &self,
        py: Python<'py>,
        program: &Bound<'py, PyAny>,
        target: Option<&Bound<'py, PyAny>>,
        at_most: usize,
        limits: Option<Limits>,
        save_queries: Option<PathBuf>,
    ) -> PyResult<ValuesAnswer<'py>> {
        let program = self.at(program, target)?;
        let options = options(py, limits, save_queries)?;
        let answer =
            ask(py, &program, format!("values {at_most}"), options, |asked, interrupted| {
                let inputs = asked.values(at_most, interrupted)?.into_iter();
                let inputs =
                    inputs.map(|(value, input)| (Part::Number(value.into()), Part::Term(input)));
                Ok(Part::object("Values", [Part::Dict(inputs.collect())]))
            });
        answer.map(ValuesAnswer)
    }

    /// What a program works out from its arguments, registers and memory.
    ///
    /// >>> c = Definition.builtin("tree", language="c")
    /// >>> hidden = c.parse("uint32 f(uint32 a, uint32 b) { return (a ^ b) + 2 * (a & b); }")
    /// >>> [case.end for case in c.summarize(hidden).cases]
    /// ['returned(a0 + a1)']
    #[pyo3(signature = (program, *, limits = None, save_queries = None))]
    fn summarize<'py>(
        &self,
        py: Python<'py>,
        program: &Bound<'py, PyAny>,
        limits: Option<Limits>,
        save_queries: Option<PathBuf>,
    ) -> PyResult<SummaryAnswer<'py>> {
        let program = self.at(program, None)?;
        let options = options(py, limits, save_queries)?;
        let answer = ask(py, &program, "summarize", options, |asked, interrupted| {
            let cases = asked.summarize(interrupted)?.into_iter().map(|case| {
                let Case { when, end, calls, writes } = case;
                let (calls, writes) = (Part::texts(calls), Part::dict(writes));
                Part::object("Case", [Part::Text(when), Part::Text(end), calls, writes])
            });
            Ok(Part::object("Summary", [Part::Tuple(cases.collect())]))
        });
        answer.map(SummaryAnswer)
    }

    /// Tries to prove every claim of the definition, and gives the answer for each by its file and
    /// line. A claim with `[trusted]` has no answer. The limits are for each claim.
    ///
    /// >>> Definition.from_k("examples/robot.k").prove()
    /// {'examples/robot.k:21': Proved()}
    #[pyo3(signature = (*, limits = None))]
    fn prove<'py>(&self, py: Python<'py>, limits: Option<Limits>) -> PyResult<ProofAnswers<'py>> {
        prove_all(py, &self.0, options(py, limits, None)?)
    }

    fn __getattr__(&self, name: &str) -> PyResult<Constructor> {
        let symbol = self.0.find(name).map_err(PyAttributeError::new_err)?;
        Ok(Constructor { language: Arc::clone(&self.0), symbol })
    }

    fn __dir__<'py>(slf: &Bound<'py, Self>) -> PyResult<Vec<String>> {
        let mut names: Vec<String> = slf.get_type().dir()?.extract()?;
        names.extend_from_slice(slf.get().0.engine().names());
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
    /// The term for a program, or for what is in one place when it ends.
    fn at<'py>(
        &self,
        program: &Bound<'py, PyAny>,
        place: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Term> {
        match place {
            None => self.program(program),
            Some(place) => {
                let watched = ("watch", program, place).into_pyobject(program.py())?;
                self.convert(&watched, None, None, "data")
            }
        }
    }

    /// The term for a program or a whole configuration. A str has to be a program by itself: most
    /// often it is code that nobody has parsed.
    fn program(&self, data: &Bound<'_, PyAny>) -> PyResult<Term> {
        let is_text = data.is_instance_of::<PyString>();
        self.convert(data, self.0.program_sort().filter(|_| is_text), None, "program")
    }

    /// A str is what a program can read, and any other data is a term.
    fn given(&self, input: Option<&Bound<'_, PyAny>>) -> PyResult<Given> {
        let Some(input) = input else { return Ok(Given::Text(String::new())) };
        match input.extract() {
            Ok(text) => Ok(Given::Text(text)),
            Err(_) => Ok(Given::Term(self.convert(input, None, None, "input")?)),
        }
    }

    /// The term for some data that has to belong to the sort `place`, if there is one. `root` is what
    /// errors call the data.
    fn convert<'py>(
        &self,
        data: &Bound<'py, PyAny>,
        place: Option<SortId>,
        default: Option<Default<'py>>,
        root: &str,
    ) -> PyResult<Term> {
        let terms = &Terms::current(&self.0);
        let converter = Converter { terms, default: default.map(|default| default.0) };
        let term =
            converter.convert(data, place, 0).map_err(|wrong| wrong.raise(data.py(), root))?;
        Ok(Term::new(terms, term))
    }
}
