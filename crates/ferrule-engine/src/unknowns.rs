//! How a run goes on when it meets values that aren't known.

use ferrule_builtins::{Call, Outcome, Problem};
use ferrule_term::{Store, TermId};

/// Computes with unknown values. Without it, a run stops at the first operation on one.
pub trait Unknowns {
    /// Computes the operation `hook`, some of whose arguments are unknown. The result can be a new
    /// unknown.
    fn apply(&mut self, hook: &'static str, call: &mut Call) -> Outcome;

    /// The same for an operation that a rule does on a map or a list by matching it, or by putting it
    /// together.
    fn part(&mut self, _hook: &'static str, _call: &mut Call) -> Outcome {
        Err(Problem::Unknown)
    }

    /// A step is complete: whatever was computed for it was needed.
    fn stepped(&mut self) {}

    /// Whether an unknown Boolean has been decided for the current run.
    fn decide(&mut self, store: &Store, condition: TermId) -> Option<bool>;
}

/// How far a run with unknown values has come.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Partial {
    /// The last configuration.
    pub term: TermId,
    /// How many rewrite rules were applied to get there.
    pub steps: u64,
    /// How many rules were applied, those of functions included.
    pub applied: u64,
    /// Why it has stopped.
    pub pause: Pause,
}

/// Why a run with unknown values has stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pause {
    /// No rule fits the configuration.
    Finished,
    /// It has come as far as it was asked to.
    Depth,
    /// What happens next depends on this unknown term.
    Depends(TermId),
}
