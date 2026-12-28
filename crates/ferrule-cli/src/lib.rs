//! The `ferrule` command. It is a library because the Python package has the same command.
//!
//! ```
//! let command = ["ferrule", "prove", "../../examples/robot.k"];
//! assert_eq!(ferrule_cli::run(command.map(Into::into)), 0);
//! ```

mod questions;

use clap::{Args, Parser, Subcommand};
use ferrule_engine::{Engine, Input, Limits, Reach, SearchError, Stop};
use ferrule_kore::Rule;
use ferrule_language::Language;
use ferrule_prove::{Answer, GaveUp, prove};
use ferrule_term::{Store, TermId};
use questions::Question;
use std::ffi::OsString;
use std::fmt::Display;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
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
    #[command(flatten)]
    Question(Question),
    /// Try to prove every claim of a definition
    Prove(Claims),
}

#[derive(Args)]
struct Claims {
    #[command(flatten)]
    source: Source,
    #[command(flatten)]
    effort: Effort,
}

/// How much work one question or one claim may be.
#[derive(Args)]
struct Effort {
    /// The Z3 to run
    #[arg(long, value_name = "PROGRAM", env = "FERRULE_Z3", default_value = "z3")]
    z3: PathBuf,
    /// Give up on a question or a claim after this many seconds
    #[arg(long, value_name = "SECONDS", default_value_t = 60.0)]
    seconds: f64,
    /// Give up when the terms, or Z3, need more than this many MiB
    #[arg(long, value_name = "MIB", default_value_t = 1024)]
    memory: usize,
}

#[derive(Args)]
struct Source {
    /// The definition: a .k file, or the KORE text that K compiles one to
    definition: PathBuf,
    /// The main module of a .k file, if it isn't the name of the file in capitals
    #[arg(long, value_name = "MODULE")]
    main: Option<String>,
}

#[derive(Args)]
struct Program {
    #[command(flatten)]
    source: Source,
    /// The program in its own language, or as KORE text if the definition or this file is .kore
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
        Command::Question(question) => question.answer(),
        Command::Prove(claims) => prove_claims(&claims),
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
    language: Language,
    store: Store,
    start: TermId,
    limits: Limits,
}

impl Ready {
    fn show(&self, term: TermId) -> String {
        self.language.show(&self.store, term) + "\n"
    }
}

fn display(error: impl Display) -> String {
    error.to_string()
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn load(source: &Source) -> Result<Language, String> {
    Language::load(&source.definition, source.main.as_deref()).map_err(display)
}

/// Reads the program with the syntax of the language, or as KORE.
fn read_program(path: &Path, language: &Language, store: &mut Store) -> Result<TermId, String> {
    let (file, text) = (path.to_string_lossy(), read(path)?);
    let term = match path.extension().is_some_and(|extension| extension == "kore") {
        true => language.engine.definition().parse_term(store, &file, &text),
        false => language.parse(store, &file, &text, None),
    };
    term.map_err(display)
}

fn limits(program: &Program) -> Result<Limits, String> {
    let time = program.seconds.map(Duration::try_from_secs_f64).transpose().map_err(display)?;
    let memory = program.memory.saturating_mul(1 << 20);
    Ok(Limits { steps: program.steps, time: time.unwrap_or(Duration::MAX), memory })
}

fn prepare(program: &Program) -> Result<Ready, String> {
    let limits = limits(program)?;
    let language = load(&program.source)?;
    let mut store = language.engine.definition().new_store();
    let term = read_program(&program.program, &language, &mut store)?;
    let input = program.input.as_deref().map_or(Ok(String::new()), read)?;
    let start = language.engine.start(&mut store, term, Input::Text(&input))?;
    Ok(Ready { language, store, start, limits })
}

fn run_program(program: &Program, statistics: bool) -> Result<String, String> {
    let mut ready = prepare(program)?;
    let began = Instant::now();
    let Ready { language, store, start, limits } = &mut ready;
    let run = language.engine.run(store, *start, program.depth, *limits, &mut || false);
    let run = run.map_err(|stop| explain(&language.engine, store, stop))?;
    let took = began.elapsed();
    if statistics {
        eprintln!("{} steps in {:.3} s", run.steps, took.as_secs_f64());
    }
    Ok(ready.show(run.term))
}

fn search(program: &Program, endings: usize) -> Result<String, String> {
    let mut ready = prepare(program)?;
    let Ready { language, store, start, limits } = &mut ready;
    let reach = Reach { depth: program.depth, endings };
    let ends = language.engine.search(store, *start, reach, *limits, &mut || false);
    let ends = ends.map_err(|error| match error {
        SearchError::Stop(stop) => explain(&language.engine, store, stop),
        SearchError::Refusal(refusal) => refusal.to_string(),
    })?;
    Ok(ends.into_iter().map(|end| ready.show(end)).collect())
}

impl Effort {
    fn limits(&self) -> Result<Limits, String> {
        let time = Duration::try_from_secs_f64(self.seconds).map_err(display)?;
        Ok(Limits { steps: u64::MAX, time, memory: self.memory.saturating_mul(1 << 20) })
    }
}

/// Gives one line for each claim, and what was in the way of a proof. There is an answer only if
/// everything is proved.
fn prove_claims(asked: &Claims) -> Result<String, String> {
    let language = load(&asked.source)?;
    let claims = &language.engine.definition().claims;
    if claims.is_empty() {
        return Err(format!("{}: there is no claim to prove", asked.source.definition.display()));
    }
    let (solver, limits) = (asked.effort.z3.clone(), asked.effort.limits()?);
    let options = ferrule_prove::Options { solver, limits };
    let (store, proofs) = prove(&language.engine, options, &mut || false);
    let show = |term| language.show(&store, term);
    let text: String = proofs.iter().map(|proof| describe(claims, proof, &show)).collect();
    let is_proved = proofs.iter().all(|proof| !matches!(proof.answer, Answer::GaveUp(_)));
    if is_proved { Ok(text) } else { Err(text.trim_end().to_owned()) }
}

fn describe(
    claims: &[Rule],
    proof: &ferrule_prove::Proof,
    show: &dyn Fn(TermId) -> String,
) -> String {
    let answer = match &proof.answer {
        Answer::Trusted => "trusted\n".to_owned(),
        Answer::Proved { trusted } if trusted.is_empty() => "proved\n".to_owned(),
        Answer::Proved { trusted } => {
            let trusted: Vec<String> = trusted.iter().map(|&claim| place(claims, claim)).collect();
            format!("proved, if the trusted claims hold: {}\n", trusted.join(", "))
        }
        Answer::GaveUp(why) => gave_up(why, show),
    };
    format!("{}: {answer}", place(claims, proof.claim))
}

fn place(claims: &[Rule], claim: usize) -> String {
    let origin = &claims[claim].origin;
    format!("{}:{}", origin.file, origin.line)
}

fn gave_up(why: &GaveUp, show: impl Fn(TermId) -> String) -> String {
    let mut text = format!("gave up: {}\n", why.reason);
    if let Some(configuration) = why.configuration {
        text += &format!("{}\n", show(configuration));
    }
    for condition in &why.conditions {
        text += &format!("  where {condition}\n");
    }
    text
}

fn explain(engine: &Engine, store: &Store, stop: Stop) -> String {
    format!("gave up: {}", stop.explain(engine.definition(), store))
}
