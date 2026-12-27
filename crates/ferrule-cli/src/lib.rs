//! The `ferrule` command. It is a library because the Python package has the same command.

use clap::{Args, Parser, Subcommand};
use ferrule_engine::{Engine, Limits, Reach, SearchError, Stop};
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
    /// The definition, as KORE text
    definition: PathBuf,
    /// The program or a whole configuration, as KORE text
    program: PathBuf,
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
    store: Store,
    start: TermId,
    limits: Limits,
}

fn text(error: impl Display) -> String {
    error.to_string()
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn prepare(program: &Program) -> Result<Ready, String> {
    let file = program.definition.to_string_lossy();
    let definition = Definition::from_kore(&file, &read(&program.definition)?).map_err(text)?;
    let engine = Engine::new(definition).map_err(text)?;
    let definition = engine.definition();
    let mut store = Store::above(Arc::clone(&definition.store));
    let file = program.program.to_string_lossy();
    let term = definition.parse_term(&mut store, &file, &read(&program.program)?);
    let input = program.input.as_deref().map_or(Ok(String::new()), read)?;
    let start = engine.start(&mut store, term.map_err(text)?, &input)?;
    let time = match program.seconds {
        Some(seconds) => Duration::try_from_secs_f64(seconds).map_err(text)?,
        None => Duration::MAX,
    };
    let limits =
        Limits { steps: program.steps, time, memory: program.memory.saturating_mul(1 << 20) };
    Ok(Ready { engine, store, start, limits })
}

fn run_program(program: &Program, statistics: bool) -> Result<String, String> {
    let Ready { engine, mut store, start, limits } = prepare(program)?;
    let began = Instant::now();
    let run = engine.run(&mut store, start, program.depth, limits, &mut || false);
    let run = run.map_err(|stop| explain(&engine, &store, stop))?;
    let took = began.elapsed();
    if statistics {
        eprintln!("{} steps in {:.3} s", run.steps, took.as_secs_f64());
    }
    Ok(format!("{}\n", engine.definition().print(&store, run.term)))
}

fn search(program: &Program, endings: usize) -> Result<String, String> {
    let Ready { engine, mut store, start, limits } = prepare(program)?;
    let reach = Reach { depth: program.depth, endings };
    let ends = engine.search(&mut store, start, reach, limits, &mut || false);
    let ends = ends.map_err(|error| match error {
        SearchError::Stop(stop) => explain(&engine, &store, stop),
        SearchError::Refusal(refusal) => refusal.to_string(),
    })?;
    let print = |end| format!("{}\n", engine.definition().print(&store, end));
    Ok(ends.into_iter().map(print).collect())
}

fn explain(engine: &Engine, store: &Store, stop: Stop) -> String {
    format!("gave up: {}", stop.explain(engine.definition(), store))
}
