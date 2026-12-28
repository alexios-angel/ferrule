//! Reads a language's `.k` files and turns them into KORE, which the engine loads.
//!
//! The way of a definition through the modules here:
//!
//! 1. `parser` reads modules, `syntax` declarations and the bare text of rules. `modules` finds out
//!    which module sees which, and `language` collects what they declare.
//! 2. `grammar` makes the grammar for the rules of each module. `scanner`, `earley` and `tree` read
//!    the text of a rule with it, and `typing` works out the sorts of its variables.
//! 3. `rule` makes rules out of `strict` and contexts, `macros` applies macros, and `complete`
//!    fills in the cells that a rule doesn't mention.
//! 4. `emit` writes everything as KORE.
//!
//! Programs are read with the same parser, but another grammar.
//!
//! ```
//! let lamp = r#"
//!     module LAMP
//!       syntax Lamp ::= "on" | "off"
//!       rule on => off
//!     endmodule
//! "#;
//! let lamp = ferrule_front::compile("lamp.k", lamp, None)?;
//! assert!(lamp.kore().contains("sort SortLamp{}"));
//!
//! // It also knows how programs are written.
//! assert!(lamp.parse("program", "on", Some("Lamp")).is_ok());
//! let error = lamp.parse("program", "broken", Some("Lamp")).unwrap_err();
//! assert!(error.to_string().starts_with("program:1:1"));
//! # Ok::<(), ferrule_front::Error>(())
//! ```

mod attributes;
mod cells;
mod complete;
mod earley;
mod emit;
mod grammar;
mod language;
mod macros;
mod modules;
mod outer;
mod parser;
mod rule;
mod scanner;
mod show;
mod source;
mod streams;
mod term;
mod tree;
mod typing;
mod words;

mod compile;
mod program;

pub use compile::{compile, compile_with};
pub use ferrule_kore::Error;
pub use program::Compiled;
