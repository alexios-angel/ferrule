//! Asks Z3 about formulas in SMT-LIB. Z3 runs as a process of its own.
//!
//! One process serves many questions. Each starts from nothing, so that an answer never depends on
//! the questions before it. The limit on steps decides when Z3 gives up, because that gives the
//! same answer every time. The clock only stops a process that doesn't react.
//!
//! ```
//! use ferrule_smt::{Answer, Query, Solver, z3};
//! use std::time::Duration;
//!
//! // Which byte gives 1 if it is multiplied by 3?
//! let query = Query {
//!     text: "(declare-const x (_ BitVec 8)) (assert (= (bvmul x #x03) #x01))".to_owned(),
//!     wanted: vec!["x".to_owned()],
//! };
//! let mut solver = Solver::new(&z3(), 512);
//! let answer = solver.ask(&query, 1_000_000, Duration::from_secs(10), &mut || false)?;
//! assert_eq!(answer, Answer::Sometimes(vec![171_u8.into()]));
//! # Ok::<(), std::io::Error>(())
//! ```

mod answer;

use answer::values;
use num_bigint::BigUint;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// What Z3 says about a formula.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Answer {
    /// No input makes it true.
    Never,
    /// This input does: the values that were asked for, in the same order.
    Sometimes(Vec<BigUint>),
    /// Z3 doesn't know. This must never be taken for one of the others.
    Unknown(Reason),
}

/// Why Z3 doesn't know.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Reason {
    /// It has reached its limit on steps.
    Steps,
    /// It has reached the limit on time.
    Time,
    /// Anything else, in Z3's own words.
    Other(String),
}

/// A question.
#[derive(Clone, Debug, Default)]
pub struct Query {
    /// The declarations and assertions.
    pub text: String,
    /// The names of values or other expressions that make up an input.
    pub wanted: Vec<String>,
}

/// The Z3 to run: the program that `FERRULE_Z3` names in the environment, or else `z3`.
pub fn z3() -> PathBuf {
    std::env::var_os("FERRULE_Z3").map_or_else(|| "z3".into(), PathBuf::from)
}

/// A running Z3.
pub struct Solver {
    program: PathBuf,
    /// In MiB.
    memory: u64,
    process: Option<Process>,
}

struct Process {
    child: Child,
    input: ChildStdin,
    /// The lines that Z3 prints, read by a thread because reading can't be given a time limit.
    lines: Receiver<String>,
}

impl Drop for Process {
    fn drop(&mut self) {
        // It may have ended by itself. Without `wait` it would stay in the list of processes.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Z3 prints this after each answer.
const END: &str = "end-of-answer";

/// How long to wait before looking whether somebody wants to stop.
const PATIENCE: Duration = Duration::from_millis(50);

impl Solver {
    /// Prepares to run `program`, which may use this many MiB. It starts with the first question.
    pub fn new(program: &Path, memory: u64) -> Solver {
        Solver { program: program.to_owned(), memory, process: None }
    }

    /// Asks whether the assertions can all be true. `steps` is Z3's own measure, its `rlimit`.
    /// `interrupted` is called now and then, and stops it like the end of the time.
    pub fn ask(
        &mut self,
        query: &Query,
        steps: u64,
        time: Duration,
        interrupted: &mut dyn FnMut() -> bool,
    ) -> io::Result<Answer> {
        if time.is_zero() {
            return Ok(Answer::Unknown(Reason::Time));
        }
        let mut process = match self.process.take() {
            Some(process) => process,
            None => self.start()?,
        };
        // A clock can only count so far, and nobody waits longer than a year.
        let deadline = Instant::now() + time.min(Duration::from_secs(1 << 25));
        writeln!(process.input, "(reset)\n(set-option :rlimit {steps})")?;
        writeln!(process.input, "{}\n(check-sat)\n(echo \"{END}\")", query.text)?;
        process.input.flush()?;
        let Some(lines) = process.answer(deadline, interrupted) else {
            // Dropping the process ends it. The next question gets a new one.
            return Ok(Answer::Unknown(Reason::Time));
        };
        let answer = match lines.first().map(String::as_str) {
            Some("unsat") => Answer::Never,
            Some("sat") if query.wanted.is_empty() => Answer::Sometimes(Vec::new()),
            Some("sat") => match process.input_for(query, deadline, interrupted)? {
                Some(input) => Answer::Sometimes(input),
                None => return Ok(Answer::Unknown(Reason::Time)),
            },
            Some("unknown") => {
                writeln!(process.input, "(get-info :reason-unknown)\n(echo \"{END}\")")?;
                process.input.flush()?;
                match process.answer(deadline, interrupted) {
                    Some(why) => Answer::Unknown(reason(&why.concat())),
                    None => return Ok(Answer::Unknown(Reason::Time)),
                }
            }
            // Not a word that Z3 answers with, such as an error or the end of the process.
            _ => return Ok(Answer::Unknown(Reason::Other(lines.join(" ")))),
        };
        self.process = Some(process);
        Ok(answer)
    }

    fn start(&self) -> io::Result<Process> {
        let mut command = Command::new(&self.program);
        command.args(["-in", "-smt2", &format!("-memory:{}", self.memory)]);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = command.spawn()?;
        let input = child.stdin.take().expect("it is a pipe");
        let output = BufReader::new(child.stdout.take().expect("it is a pipe"));
        let (send, lines) = channel();
        std::thread::spawn(move || {
            let mut lines = output.lines().map_while(Result::ok);
            // It stops when nobody listens any more.
            let _ = lines.try_for_each(|line| send.send(line));
        });
        Ok(Process { child, input, lines })
    }
}

fn reason(why: &str) -> Reason {
    match why {
        why if why.contains("resource") || why.contains("rlimit") || why.contains("canceled") => {
            Reason::Steps
        }
        why => Reason::Other(why.to_owned()),
    }
}

impl Process {
    /// The lines up to the end of an answer. `None` if there is no time left.
    fn answer(
        &mut self,
        deadline: Instant,
        interrupted: &mut dyn FnMut() -> bool,
    ) -> Option<Vec<String>> {
        let mut found = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left.min(PATIENCE)) {
                Ok(line) if line == END => return Some(found),
                Ok(line) => found.push(line),
                Err(RecvTimeoutError::Timeout) if left <= PATIENCE || interrupted() => return None,
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => return Some(vec![format!("Z3 has ended: {}", found.join(" "))]),
            }
        }
    }

    fn input_for(
        &mut self,
        query: &Query,
        deadline: Instant,
        interrupted: &mut dyn FnMut() -> bool,
    ) -> io::Result<Option<Vec<BigUint>>> {
        writeln!(self.input, "(get-value ({}))\n(echo \"{END}\")", query.wanted.join(" "))?;
        self.input.flush()?;
        let Some(lines) = self.answer(deadline, interrupted) else { return Ok(None) };
        let found = values(&lines.join(" "));
        let complete = found.filter(|found| found.len() == query.wanted.len());
        complete.map(Some).ok_or_else(|| io::Error::other(format!("Z3 said {}", lines.join(" "))))
    }
}
