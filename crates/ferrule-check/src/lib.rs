//! Says whether two programs mean the same.
//!
//! "Same" has a direction. For every input for which the original is defined, the proposed program
//! has to be defined as well, with the same result, the same calls in the same order, and the same
//! bytes in the memory that a caller can see.

mod access;
mod compare;
mod decide;
mod loops;
mod meeting;
mod rule;
mod trace;

pub use compare::What;
pub use decide::{Did, Difference, Facts, Pair, Program, Verdict, equivalent};
pub use loops::Match;
pub use rule::{Rule, check_rule};
