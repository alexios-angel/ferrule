//! Says whether two programs mean the same.
//!
//! "Same" has a direction. For every input for which the original is defined, the proposed program
//! has to be defined as well, with the same result, the same calls in the same order, and the same
//! bytes in the memory that a caller can see.

mod access;
mod check;
mod compare;
mod decide;
mod loops;
mod meeting;
mod pair;
mod rule;
mod trace;

pub use compare::What;
pub use decide::equivalent;
pub use pair::{Did, Difference, Facts, Match, Pair, Program, Verdict};
pub use rule::{Rule, check_rule};
