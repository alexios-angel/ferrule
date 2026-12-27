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
pub use question::GaveUp;
