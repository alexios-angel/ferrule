//! Runs programs whose input isn't known.
//!
//! ```
//! use ferrule_language::{Language, Target};
//! use ferrule_symbolic::{Always, Asked, Options};
//!
//! let c = Language::builtin("tree", &Target { language: Some("c"), ..Target::default() })?;
//! let mut store = c.engine.definition().new_store();
//! let odd = "bool f(uint32 a) { return (a | 1) % 2 == 1; }";
//! let odd = c.parse(&mut store, "odd.c", odd, None)?;
//!
//! let mut asked = Asked::new(&c.engine, store, odd, Options::default());
//! assert_eq!(asked.always(&mut || false), Ok(Always::Yes));
//! let cases = asked.summarize(&mut || false).unwrap();
//! assert_eq!(cases[0].end, "returned(1)");
//! # Ok::<(), ferrule_language::Error>(())
//! ```

mod ask;
#[cfg(test)]
mod division_tests;
mod explore;
mod formula;
mod gave_up;
mod hooks;
mod join;
mod memory;
mod op;
#[cfg(test)]
mod program_tests;
mod prove;
mod question;
mod run;
mod show;
mod side;
mod state;
#[cfg(test)]
mod tests;
mod value;

pub use ask::{Always, Asked, Case};
pub use gave_up::{GaveUp, stopped};
pub use hooks::{Access, Context, Rules};
pub use join::{How, join};
pub use memory::{Aliasing, Chunk, Frame, MEMORY, Memory, Obstacle, Place, Start, put_together};
pub use question::{Options, Possible, Question};
pub use side::{Call, End, Side};
pub use state::State;
pub use value::{Input, ValueId, Values};
