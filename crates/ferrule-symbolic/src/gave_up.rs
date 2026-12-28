//! Why there is no answer.

use ferrule_engine::{Limit, Stop};
use ferrule_kore::Definition;
use ferrule_term::Store;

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

/// Why a run has no end, in words.
pub fn stopped(stop: Stop, definition: &Definition, store: &Store) -> GaveUp {
    let timed_out = matches!(stop, Stop::Limit(Limit::Time) | Stop::Interrupted);
    GaveUp { reason: stop.explain(definition, store).to_string(), timed_out }
}
