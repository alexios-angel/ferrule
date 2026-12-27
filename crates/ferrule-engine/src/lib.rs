//! Compiles the functions of a definition to decision trees, and computes them.

mod code;
mod compile;
mod condition;
mod engine;
mod expression;
mod machine;
mod rows;
mod tree;

pub use compile::Refusal;
pub use engine::{Engine, Interrupted, Limit, Limits, Stop};
