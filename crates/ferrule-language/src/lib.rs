//! A language that is ready to use: its rules are compiled, and it reads and prints programs.
//!
//! ```
//! use ferrule_engine::{Input, Limits};
//! use ferrule_language::Language;
//!
//! let sums = r#"
//!     module SUMS
//!       imports INT
//!       syntax Exp ::= Int | Exp "+" Exp [left, strict]
//!       syntax KResult ::= Int
//!       configuration <k> $PGM:Exp </k>
//!       rule A:Int + B:Int => A +Int B
//!     endmodule
//! "#;
//! let language = Language::from_k("sums.k", sums, None)?;
//!
//! // Terms are in a store, and every question can have its own.
//! let mut store = language.engine.definition().new_store();
//! let program = language.parse(&mut store, "program", "1 + 2 + 3", None)?;
//! let start = language.engine.start(&mut store, program, Input::Text(""))?;
//! let run = language.engine.run(&mut store, start, u64::MAX, Limits::default(), &mut || false);
//! let end = run.expect("nothing is unknown here").term;
//! assert!(language.show(&store, end).contains("<k> 6 </k>"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod builtin;

pub use builtin::{Target, builtin, compile};

use ferrule_engine::{Engine, Refusal};
use ferrule_front::Compiled;
use ferrule_kore::{Definition, readable_sort};
use ferrule_term::{Store, TermId};
use std::fmt::{self, Display, Formatter};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, io};

/// A language that is ready to use. Threads can share it.
pub struct Language {
    /// Runs programs.
    pub engine: Engine,
    /// How programs are written. KORE doesn't say that.
    pub syntax: Option<Arc<Compiled>>,
}

/// Why a language can't be loaded.
#[derive(Debug)]
pub enum Error {
    /// This file can't be read.
    File(PathBuf, io::Error),
    /// Something in the definition is wrong, or not supported.
    Definition(ferrule_kore::Error),
    /// The engine can't compile a rule.
    Rule(Refusal),
    /// No definition that comes with Ferrule has such a name or such an option.
    Option(String),
    /// The definition has no `ruleCases`.
    NoRules,
}

impl Language {
    /// Loads a `.k` file, or the KORE that K compiles one to if the file isn't called `.k`. The main
    /// module of a `.k` file has the name of the file in capitals, unless it is given.
    pub fn load(path: &Path, main: Option<&str>) -> Result<Language, Error> {
        let text = fs::read_to_string(path).map_err(|error| Error::File(path.into(), error))?;
        let file = path.to_string_lossy();
        match path.extension().is_some_and(|extension| extension == "k") {
            true => Language::from_k(&file, &text, main),
            false => Language::from_kore(&file, &text),
        }
    }

    /// Loads `"pcode"` or `"tree"`, the definitions that come with Ferrule.
    pub fn builtin(name: &str, target: &Target) -> Result<Language, Error> {
        Language::new(builtin(name, target)?)
    }

    /// Loads the text of a `.k` file. `file` is what errors call it, and the files that it requires
    /// are looked for beside that, and then among those that come with Ferrule.
    pub fn from_k(file: &str, text: &str, main: Option<&str>) -> Result<Language, Error> {
        Language::new(compile(file, text, main, |path| fs::read_to_string(path))?)
    }

    /// Loads KORE. `file` is what errors call it.
    pub fn from_kore(file: &str, text: &str) -> Result<Language, Error> {
        let engine = Engine::new(Definition::from_kore(file, text)?)?;
        Ok(Language { engine, syntax: None })
    }

    /// Makes a language of a `.k` file that was read already.
    pub fn new(syntax: Compiled) -> Result<Language, Error> {
        let mut definition = Definition::from_kore(&syntax.files()[0].0, syntax.kore())?;
        let syntax = Arc::new(syntax);
        let shared = Arc::clone(&syntax);
        // Every message about a term is then written in its language as well.
        definition.writer =
            Some(Box::new(move |definition, store, term| shared.show(definition, store, term)));
        Ok(Language { engine: Engine::new(definition)?, syntax: Some(syntax) })
    }

    /// Reads a program, or a term of the sort that is given. `file` is what errors call the text. It
    /// has to be KORE if nothing is known about the syntax.
    pub fn parse(
        &self,
        store: &mut Store,
        file: &str,
        text: &str,
        sort: Option<&str>,
    ) -> Result<TermId, ferrule_kore::Error> {
        let definition = self.engine.definition();
        match &self.syntax {
            Some(syntax) => definition.parse_term(store, file, &syntax.parse(file, text, sort)?),
            None => definition.parse_term(store, file, text),
        }
    }

    /// A rewrite rule as a term, for `ferrule_check::Rule`: the code before it, the code after it and
    /// its conditions. The definition says with `ruleCases` how these are written.
    pub fn rule(&self, store: &mut Store, texts: [&str; 3]) -> Result<TermId, Error> {
        let definition = self.engine.definition();
        let cases = self.engine.find("ruleCases").ok_or(Error::NoRules)?;
        let mut parts = Vec::new();
        for (text, &sort) in texts.into_iter().zip(&definition.symbol(cases).args) {
            let sort = readable_sort(&definition.sort(sort).name);
            parts.push(self.parse(store, "<rule>", text, Some(&sort))?);
        }
        Ok(store.app(cases, &parts))
    }

    /// A term as text that [`Language::parse`] can read.
    pub fn show(&self, store: &Store, term: TermId) -> String {
        self.engine.definition().show(store, term)
    }
}

impl From<ferrule_kore::Error> for Error {
    fn from(error: ferrule_kore::Error) -> Error {
        Error::Definition(error)
    }
}

impl From<Refusal> for Error {
    fn from(refusal: Refusal) -> Error {
        Error::Rule(refusal)
    }
}

impl Display for Error {
    fn fmt(&self, out: &mut Formatter) -> fmt::Result {
        match self {
            Error::File(path, error) => write!(out, "{}: {error}", path.display()),
            Error::Definition(error) => error.fmt(out),
            Error::Rule(refusal) => refusal.fmt(out),
            Error::Option(message) => out.write_str(message),
            Error::NoRules => {
                out.write_str("this definition doesn't say how to check rewrite rules")
            }
        }
    }
}

impl std::error::Error for Error {}
