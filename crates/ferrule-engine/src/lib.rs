//! Compiles the rules of a definition to decision trees, and runs them.
//!
//! ```
//! use ferrule_engine::{Engine, Limits};
//! use ferrule_kore::Definition;
//! use ferrule_term::Store;
//! use std::{fs, sync::Arc, time::Duration};
//!
//! let imp = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/k/imp");
//! let definition = fs::read_to_string(format!("{imp}/definition.kore"))?;
//! let start = fs::read_to_string(format!("{imp}/results/sum.imp.start.kore"))?;
//!
//! let engine = Engine::new(Definition::from_kore("definition.kore", &definition)?)?;
//! let mut store = Store::above(Arc::clone(&engine.definition().store));
//! let start = engine.definition().parse_term(&mut store, "start.kore", &start)?;
//! let limits = Limits { steps: 10_000, time: Duration::from_secs(5), memory: 64 << 20 };
//! let run = engine.run(&mut store, start, u64::MAX, limits, &mut || false).unwrap();
//! assert!(run.finished);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod code;
mod compile;
mod condition;
mod engine;
mod expression;
mod machine;
mod outline;
mod replay;
mod rows;
mod tree;
mod unknowns;

pub use compile::Refusal;
pub use engine::{Engine, Input, Interrupted, Limit, Limits, Reach, Run, SearchError, Stop};
pub use unknowns::{Partial, Pause, Unknowns};
