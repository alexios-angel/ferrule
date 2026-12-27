//! What all parts of one question share: its values, its inputs, its solver and its limits.

use crate::ask::Options;
use crate::formula::formula;
use crate::hooks::Context;
use crate::input::Input;
use crate::rules::Rules;
use crate::value::ValueId;
use ferrule_engine::{Interrupted, Limits, Stop};
use ferrule_smt::{Answer, Reason, Solver};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Why a question has no answer.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct GaveUp {
    /// The reason in words.
    pub reason: String,
    /// Whether it was the clock, so that another try can end in another way.
    pub timed_out: bool,
}

impl GaveUp {
    /// Gives up for a reason that more time wouldn't change.
    pub fn because(reason: impl Into<String>) -> GaveUp {
        GaveUp { reason: reason.into(), timed_out: false }
    }

    /// Gives up because the time has run out.
    pub fn time() -> GaveUp {
        GaveUp { reason: "the limit on time was reached".to_owned(), timed_out: true }
    }
}

/// Whether there is an input for which some conditions hold.
#[derive(Debug)]
pub enum Possible {
    /// Never.
    No,
    /// The number of one in [`Question::inputs`].
    Yes(usize),
    /// Nobody knows.
    Maybe(GaveUp),
}

/// How many inputs are tried before the solver is asked.
const FIRST_INPUTS: u64 = 24;

/// How much work the solver may do for one condition, in its own measure.
const SOLVER_STEPS: u64 = 4_000_000;

/// Solvers that wait for the next question. Starting one takes longer than most questions.
static IDLE: Mutex<Vec<(PathBuf, Solver)>> = Mutex::new(Vec::new());

/// What all parts of one question share.
pub struct Question<'i> {
    /// The values and memories.
    pub context: Context,
    /// The concrete inputs that were tried or found.
    pub inputs: Vec<Input>,
    limits: Limits,
    /// Whether somebody wants it to stop.
    pub interrupted: Interrupted<'i>,
    deadline: Option<Instant>,
    /// How many rules may still be applied.
    steps_left: u64,
    program: PathBuf,
    solver: Option<Solver>,
    /// How often the solver was asked.
    pub asked: u64,
    save_queries: Option<PathBuf>,
}

impl Drop for Question<'_> {
    fn drop(&mut self) {
        if let (Some(solver), Ok(mut idle)) = (self.solver.take(), IDLE.lock()) {
            idle.push((std::mem::take(&mut self.program), solver));
        }
    }
}

impl<'i> Question<'i> {
    /// Starts a question.
    pub fn new(options: &Options, rules: Rules, interrupted: Interrupted<'i>) -> Question<'i> {
        let limits = options.limits;
        Question {
            context: Context::new(rules),
            inputs: (0..FIRST_INPUTS).map(Input::from_seed).collect(),
            limits,
            interrupted,
            deadline: Instant::now().checked_add(limits.time),
            steps_left: limits.steps,
            program: options.solver.to_owned(),
            solver: None,
            asked: 0,
            save_queries: options.save_queries.map(Path::to_owned),
        }
    }

    /// What is left of the limits.
    pub fn limits(&self) -> Limits {
        Limits { steps: self.steps_left, time: self.time_left(), memory: self.limits.memory }
    }

    /// How much of the time limit is left.
    pub fn time_left(&self) -> Duration {
        match self.deadline {
            Some(deadline) => deadline.saturating_duration_since(Instant::now()),
            None => Duration::MAX,
        }
    }

    /// Counts steps against the limit.
    pub fn count_steps(&mut self, steps: u64) {
        self.steps_left = self.steps_left.saturating_sub(steps);
    }

    /// Allows only so many steps for what comes next. Gives what [`Question::end_limit`] needs.
    pub fn limit_steps(&mut self, most: u64) -> [u64; 2] {
        let all = self.steps_left;
        self.steps_left = all.min(most);
        [all, self.steps_left]
    }

    /// Ends such a limit.
    pub fn end_limit(&mut self, [all, some]: [u64; 2]) {
        self.steps_left = all - (some - self.steps_left);
    }

    /// Whether all conditions can hold at once. `witnesses` are inputs that are tried first.
    pub fn possible(&mut self, conditions: &[ValueId], witnesses: &[usize]) -> Possible {
        let values = &mut self.context.values;
        let mut open: Vec<ValueId> = Vec::new();
        let mut seen = HashSet::new();
        for &condition in conditions {
            match values.as_number(condition).map(|number| number.bit(0)) {
                Some(true) => {}
                Some(false) => return Possible::No,
                None if seen.insert(condition) => open.push(condition),
                None => {}
            }
        }
        for &condition in &open {
            if seen.contains(&values.not(condition)) {
                return Possible::No;
            }
        }
        for &index in witnesses {
            let input = &mut self.inputs[index];
            if open.iter().rev().all(|&condition| values.holds(condition, input)) {
                return Possible::Yes(index);
            }
        }
        self.solve(&open)
    }

    fn solve(&mut self, conditions: &[ValueId]) -> Possible {
        let formula = formula(&self.context.values, conditions);
        let time = self.time_left();
        let mut solver = self.solver.take().unwrap_or_else(|| self.idle_solver());
        self.asked += 1;
        if let Err(error) = self.save(&formula.query.text) {
            return Possible::Maybe(GaveUp::because(format!("a query can't be saved: {error}")));
        }
        let answer = solver.ask(&formula.query, SOLVER_STEPS, time, self.interrupted);
        self.solver = Some(solver);
        match answer {
            Ok(Answer::Never) => Possible::No,
            Ok(Answer::Sometimes(numbers)) => {
                let mut input = formula.input(&numbers);
                let values = &mut self.context.values;
                if conditions.iter().all(|&condition| values.holds(condition, &mut input)) {
                    self.inputs.push(input);
                    return Possible::Yes(self.inputs.len() - 1);
                }
                let reason = "Z3 only knows a rough form of an operation here";
                Possible::Maybe(GaveUp::because(reason))
            }
            Ok(Answer::Unknown(Reason::Time)) => Possible::Maybe(GaveUp::time()),
            Ok(Answer::Unknown(Reason::Steps)) => {
                Possible::Maybe(GaveUp::because("Z3 has reached its limit on steps"))
            }
            Ok(Answer::Unknown(Reason::Other(why))) => {
                Possible::Maybe(GaveUp::because(format!("Z3 doesn't know: {why}")))
            }
            Err(error) => Possible::Maybe(GaveUp::because(format!("Z3 doesn't run: {error}"))),
        }
    }

    fn save(&self, query: &str) -> std::io::Result<()> {
        let Some(folder) = &self.save_queries else { return Ok(()) };
        std::fs::create_dir_all(folder)?;
        std::fs::write(
            folder.join(format!("{:04}.smt2", self.asked)),
            format!("{query}(check-sat)\n"),
        )
    }

    fn idle_solver(&self) -> Solver {
        let idle = IDLE.lock().ok().and_then(|mut idle| {
            let at = idle.iter().position(|(program, _)| *program == self.program)?;
            Some(idle.swap_remove(at).1)
        });
        idle.unwrap_or_else(|| {
            Solver::new(&self.program, (self.limits.memory as u64 >> 20).max(64))
        })
    }
}

/// Why a run has no end, in words.
pub fn stopped(
    stop: Stop,
    definition: &ferrule_kore::Definition,
    store: &ferrule_term::Store,
) -> GaveUp {
    let timed_out = matches!(stop, Stop::Limit(ferrule_engine::Limit::Time) | Stop::Interrupted);
    GaveUp { reason: stop.explain(definition, store).to_string(), timed_out }
}
