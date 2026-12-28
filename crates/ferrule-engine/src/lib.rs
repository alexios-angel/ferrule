//! Compiles the rules of a definition to decision trees, and runs them.
//!
//! ```
//! use ferrule_engine::{Engine, Limits};
//! use ferrule_kore::Definition;
//! use ferrule_term::Store;
//! use std::sync::Arc;
//!
//! // A lamp that is on goes off. Then no rule fits any more.
//! let lamp = r"[]
//!     module LAMP
//!       sort Lamp{} []
//!       symbol on{}() : Lamp{} [constructor{}()]
//!       symbol off{}() : Lamp{} [constructor{}()]
//!       axiom{} \rewrites{Lamp{}}(
//!         \and{Lamp{}}(on{}(), \top{Lamp{}}()), \and{Lamp{}}(off{}(), \top{Lamp{}}())) []
//!     endmodule []";
//! let engine = Engine::new(Definition::from_kore("lamp.kore", lamp)?)?;
//! let mut store = Store::above(Arc::clone(&engine.definition().store));
//! let on = engine.definition().parse_term(&mut store, "start", "on{}()")?;
//!
//! let run = engine.run(&mut store, on, u64::MAX, Limits::default(), &mut || false).unwrap();
//! assert!(run.finished);
//! assert_eq!(engine.definition().print(&store, run.term).to_string(), "off{}()");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! The modules, each of which uses only those before it:
//!
//! | Module | What it holds |
//! |---|---|
//! | `parts`, `ways` | what the terms of a rule are made of, and how each symbol is computed |
//! | `outline`, `code` | the instructions that rules become |
//! | `compile` | rules, turned into decision trees |
//! | `run`, `unknowns` | what a run is given and how it ends, also with unknown values |
//! | `engine` | a compiled definition |
//! | `machine` | runs the instructions |
//! | `replay` | records loops, and goes through them again without the rules |
//! | `questions` | what can be asked of an engine |

mod code;
mod compile;
mod engine;
mod machine;
mod outline;
mod parts;
mod questions;
mod replay;
mod run;
mod unknowns;
mod ways;

pub use compile::Refusal;
pub use engine::Engine;
pub use run::{Input, Interrupted, Limit, Limits, Reach, Run, SearchError, Stop};
pub use unknowns::{Partial, Pause, Unknowns};
