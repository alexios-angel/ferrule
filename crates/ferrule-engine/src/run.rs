//! What a run is given, and how it ends.

use crate::compile::Refusal;
use crate::parts::name;
use ferrule_kore::Definition;
use ferrule_term::{Store, SymbolId, TermId};
use std::fmt::{self, Display, Formatter};
use std::time::Duration;

/// What a program gets besides itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input<'a> {
    /// What it can read from its standard input.
    Text(&'a str),
    /// The value of `$INPUT` in the configuration.
    Term(TermId),
}

/// What a question may use. If it needs more, it stops.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Limits {
    /// How many rules may be applied, those of functions included.
    pub steps: u64,
    /// How much time may pass.
    pub time: Duration,
    /// How many bytes its terms may take.
    pub memory: usize,
}

impl Default for Limits {
    /// Any number of steps, any time, and 1 GiB.
    fn default() -> Limits {
        Limits { steps: u64::MAX, time: Duration::MAX, memory: 1 << 30 }
    }
}

/// One of the [`Limits`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Limit {
    /// The number of rules.
    Steps,
    /// The time.
    Time,
    /// The memory.
    Memory,
}

/// How far to go.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Reach {
    /// The most rewrite rules to apply one after the other.
    pub depth: u64,
    /// The most endings to look for.
    pub endings: usize,
}

impl Default for Reach {
    /// To every end.
    fn default() -> Reach {
        Reach { depth: u64::MAX, endings: usize::MAX }
    }
}

/// How many steps may still be taken.
#[derive(Clone, Copy)]
pub(crate) struct Left {
    pub(crate) steps: u64,
    pub(crate) applied: u64,
}

impl Left {
    /// Takes off some steps. False if there aren't enough of them.
    pub(crate) fn take(&mut self, steps: u64, applied: u64) -> bool {
        let is_enough = self.steps >= steps && self.applied >= applied;
        if is_enough {
            self.steps -= steps;
            self.applied -= applied;
        }
        is_enough
    }
}

/// Answers whether the caller wants to stop. It is asked often, but not for every step.
pub type Interrupted<'a> = &'a mut dyn FnMut() -> bool;

/// Why a question has no answer. The terms are in the store of the question.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    /// It needs more than it may use.
    Limit(Limit),
    /// The caller has asked to stop.
    Interrupted,
    /// A function isn't defined for these arguments.
    Undefined(TermId),
    /// What happens next depends on this term, which isn't known.
    Unknown(TermId),
    /// Ferrule can't compute this symbol.
    Unsupported(SymbolId),
}

impl Stop {
    /// The reason in words.
    pub fn explain<'d>(self, definition: &'d Definition, store: &'d Store) -> impl Display + 'd {
        Explained { stop: self, definition, store }
    }
}

struct Explained<'d> {
    stop: Stop,
    definition: &'d Definition,
    store: &'d Store,
}

impl Display for Explained<'_> {
    fn fmt(&self, out: &mut Formatter) -> fmt::Result {
        let print = |term| self.definition.print(self.store, term);
        match self.stop {
            Stop::Limit(Limit::Steps) => out.write_str("the limit on steps was reached"),
            Stop::Limit(Limit::Time) => out.write_str("the limit on time was reached"),
            Stop::Limit(Limit::Memory) => out.write_str("the limit on memory was reached"),
            Stop::Interrupted => out.write_str("it was interrupted"),
            Stop::Undefined(term) => write!(out, "this has no value: {}", print(term)),
            Stop::Unknown(term) => write!(out, "this isn't known: {}", print(term)),
            Stop::Unsupported(symbol) => {
                write!(out, "{} isn't supported", name(self.definition, symbol))?;
                match &self.definition.symbol(symbol).hook {
                    Some(hook) => write!(out, " (it is the built-in operation {hook})"),
                    None => out.write_str(" (it has no rules)"),
                }
            }
        }
    }
}

/// Where a run has ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Run {
    /// The last configuration.
    pub term: TermId,
    /// How many rewrite rules were applied to get there.
    pub steps: u64,
    /// Whether no rule fits it. If not, the run has only reached the depth that was asked for.
    pub finished: bool,
}

/// Why a search has no answer.
#[derive(Clone, Debug)]
pub enum SearchError {
    /// It stopped on the way.
    Stop(Stop),
    /// The rules can't be compiled for a search.
    Refusal(Refusal),
}

impl From<Stop> for SearchError {
    fn from(stop: Stop) -> SearchError {
        SearchError::Stop(stop)
    }
}

impl From<Refusal> for SearchError {
    fn from(refusal: Refusal) -> SearchError {
        SearchError::Refusal(refusal)
    }
}
