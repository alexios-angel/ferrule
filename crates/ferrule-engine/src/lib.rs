//! Compiles the rules of a definition to decision trees, and runs them.

mod code;
mod compile;
mod condition;
mod engine;
mod expression;
mod machine;
mod outline;
mod rows;
mod tree;

pub use compile::Refusal;
pub use engine::{Engine, Interrupted, Limit, Limits, Reach, Run, SearchError, Stop};
