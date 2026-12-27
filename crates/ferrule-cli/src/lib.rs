//! The `ferrule` command. It is a library because the Python package has the same command.

use clap::{Args, Parser, Subcommand};
use ferrule_engine::{Engine, Input, Limits, Reach, SearchError, Stop};
use ferrule_front::{Compiled, compile};
use ferrule_kore::Definition;
use ferrule_term::{Store, TermId};
use std::ffi::OsString;
use std::fmt::Display;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Runs programs with the rules of their language
#[derive(Parser)]
#[command(name = "ferrule", bin_name = "ferrule", version)]
struct Options {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run a program, and print the configuration in which it ends
    Run {
        #[command(flatten)]
        program: Program,
        /// Also say how many steps it took, and how long
        #[arg(long)]
        statistics: bool,
    },
    /// Follow every rule that fits, and print every configuration in which the program can end
    Search {
        #[command(flatten)]
        program: Program,
        /// Stop when this many were found
        #[arg(long, value_name = "COUNT", default_value_t = usize::MAX, hide_default_value = true)]
        endings: usize,
    },
}

#[derive(Args)]
struct Program {
    /// The definition: a .k file, or the KORE text that K compiles one to
    definition: PathBuf,
    /// The program in its own language, or as KORE text if the definition or this file is .kore
    program: PathBuf,
    /// The main module of a .k file, if it isn't the name of the file in capitals
    #[arg(long, value_name = "MODULE")]
    main: Option<String>,
    /// A file with what the program can read from its standard input
    #[arg(long, value_name = "FILE")]
    input: Option<PathBuf>,
    /// Apply at most this many rewrite rules one after the other
    #[arg(long, value_name = "COUNT", default_value_t = u64::MAX, hide_default_value = true)]
    depth: u64,
    /// Give up after this many rules, those of functions included
    #[arg(long, value_name = "COUNT", default_value_t = u64::MAX, hide_default_value = true)]
    steps: u64,
    /// Give up after this many seconds
    #[arg(long, value_name = "SECONDS")]
    seconds: Option<f64>,
    /// Give up when the terms need more than this many MiB
    #[arg(long, value_name = "MIB", default_value_t = 1024)]
    memory: usize,
}

/// Runs the command. Gives its exit code: 0 if there is an answer, 1 if there is none, and 2 if it
/// was called in a wrong way.
pub fn run(args: impl IntoIterator<Item = OsString>) -> u8 {
    let options = match Options::try_parse_from(args) {
        Ok(options) => options,
        Err(error) => {
            // This prints help and the version too. If that fails, there is nobody to tell.
            let _ = error.print();
            return u8::try_from(error.exit_code()).unwrap_or(2);
        }
    };
    let result = match options.command {
        Command::Run { program, statistics } => run_program(&program, statistics),
        Command::Search { program, endings } => search(&program, endings),
    };
    // Whoever reads the output may have seen enough, as `head` does, and that is no error.
    let written = result.map(|answer| io::stdout().write_all(answer.as_bytes()));
    match written {
        Ok(Err(error)) if error.kind() != io::ErrorKind::BrokenPipe => {
            eprintln!("the answer can't be written: {error}");
            1
        }
        Ok(_) => 0,
        Err(message) => {
            eprintln!("{message}");
            1
        }
    }
}

/// A program that is ready to run.
struct Ready {
    engine: Engine,
    /// The syntax of the language, if the definition was a .k file.
    syntax: Option<Compiled>,
    store: Store,
    start: TermId,
    limits: Limits,
}

impl Ready {
    /// A configuration in the syntax of the language, or as KORE if nothing is known about that.
    fn show(&self, term: TermId) -> String {
        let definition = self.engine.definition();
        match &self.syntax {
            Some(syntax) => syntax.show(definition, &self.store, term) + "\n",
            None => format!("{}\n", definition.print(&self.store, term)),
        }
    }
}

fn display(error: impl Display) -> String {
    error.to_string()
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

/// Loads the definition, and its syntax if it is a `.k` file.
fn load(program: &Program) -> Result<(Engine, Option<Compiled>), String> {
    let file = program.definition.to_string_lossy();
    let text = read(&program.definition)?;
    let is_k = program.definition.extension().is_some_and(|extension| extension == "k");
    let syntax = is_k.then(|| compile(&file, &text, program.main.as_deref()));
    let syntax = syntax.transpose().map_err(display)?;
    let kore = syntax.as_ref().map_or(&text[..], Compiled::kore);
    let definition = Definition::from_kore(&file, kore).map_err(display)?;
    Ok((Engine::new(definition).map_err(display)?, syntax))
}

/// Reads the program with the syntax of the language, or as KORE.
fn read_program(
    path: &Path,
    definition: &Definition,
    syntax: Option<&Compiled>,
    store: &mut Store,
) -> Result<TermId, String> {
    let file = path.to_string_lossy();
    let mut text = read(path)?;
    let is_kore = path.extension().is_some_and(|extension| extension == "kore");
    if let Some(syntax) = syntax.filter(|_| !is_kore) {
        text = syntax.parse(&file, &text, None).map_err(display)?;
    }
    definition.parse_term(store, &file, &text).map_err(display)
}

fn limits(program: &Program) -> Result<Limits, String> {
    let time = program.seconds.map(Duration::try_from_secs_f64).transpose().map_err(display)?;
    let memory = program.memory.saturating_mul(1 << 20);
    Ok(Limits { steps: program.steps, time: time.unwrap_or(Duration::MAX), memory })
}

fn prepare(program: &Program) -> Result<Ready, String> {
    let limits = limits(program)?;
    let (engine, syntax) = load(program)?;
    let definition = engine.definition();
    let mut store = Store::above(Arc::clone(&definition.store));
    let term = read_program(&program.program, definition, syntax.as_ref(), &mut store)?;
    let input = program.input.as_deref().map_or(Ok(String::new()), read)?;
    let start = engine.start(&mut store, term, Input::Text(&input))?;
    Ok(Ready { engine, syntax, store, start, limits })
}

fn run_program(program: &Program, statistics: bool) -> Result<String, String> {
    let mut ready = prepare(program)?;
    let began = Instant::now();
    let Ready { engine, store, start, limits, .. } = &mut ready;
    let run = engine.run(store, *start, program.depth, *limits, &mut || false);
    let run = run.map_err(|stop| explain(engine, store, stop))?;
    let took = began.elapsed();
    if statistics {
        eprintln!("{} steps in {:.3} s", run.steps, took.as_secs_f64());
    }
    Ok(ready.show(run.term))
}

fn search(program: &Program, endings: usize) -> Result<String, String> {
    let mut ready = prepare(program)?;
    let Ready { engine, store, start, limits, .. } = &mut ready;
    let reach = Reach { depth: program.depth, endings };
    let ends = engine.search(store, *start, reach, *limits, &mut || false);
    let ends = ends.map_err(|error| match error {
        SearchError::Stop(stop) => explain(engine, store, stop),
        SearchError::Refusal(refusal) => refusal.to_string(),
    })?;
    Ok(ends.into_iter().map(|end| ready.show(end)).collect())
}

fn explain(engine: &Engine, store: &Store, stop: Stop) -> String {
    format!("gave up: {}", stop.explain(engine.definition(), store))
}
