//! Runs programs whose input isn't known.

mod ask;
mod division;
#[cfg(test)]
mod division_tests;
mod explore;
mod form;
mod formula;
mod hooks;
mod input;
mod join;
mod memory;
mod op;
#[cfg(test)]
mod program_tests;
mod question;
mod rules;
mod run;
mod show;
mod state;
#[cfg(test)]
mod tests;
mod value;

pub use ask::{Always, Asked, Case, Options};
pub use explore::Side;
pub use hooks::{Access, Context};
pub use input::Input;
pub use join::{How, join};
pub use memory::{Aliasing, Chunk, Frame, Memory, Obstacle, Place, Start, put_together};
pub use question::{GaveUp, Possible, Question, stopped};
pub use rules::Rules;
pub use run::{Call, End, MEMORY};
pub use state::State;
pub use value::{ValueId, Values};
