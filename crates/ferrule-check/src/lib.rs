//! Says whether two programs mean the same.
//!
//! "Same" has a direction. For every input for which the original is defined, the proposed program
//! has to be defined as well, with the same result, the same calls in the same order, and the same
//! bytes in the memory that a caller can see.
//!
//! ```
//! use ferrule_check::{Pair, Program, Verdict, equivalent};
//! use ferrule_language::{Language, Target};
//! use ferrule_symbolic::Options;
//!
//! let c = Language::builtin("tree", &Target { language: Some("c"), ..Target::default() })?;
//! let read = |text| {
//!     let mut store = c.engine.definition().new_store();
//!     let term = c.parse(&mut store, "program.c", text, None)?;
//!     Ok::<_, ferrule_language::Error>(Program { engine: &c.engine, store, term })
//! };
//! let original = read("uint32 f(uint32 a) { return a % 8; }")?;
//! let proposed = read("uint32 f(uint32 a) { return a & 7; }")?;
//!
//! let mut pair = Pair::new(original, proposed, Options::default());
//! assert_eq!(equivalent(&mut pair, &mut || false), Ok(Verdict::Same));
//! # Ok::<(), ferrule_language::Error>(())
//! ```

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

/// Compiles the program in the guide, so that it stays right.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/README.md")]
struct Guide;
