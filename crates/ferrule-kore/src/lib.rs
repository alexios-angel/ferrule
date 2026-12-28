//! A language definition as data, and KORE, the text format in which K writes one down.
//!
//! [`syntax`] parses and prints KORE as text, without asking what it means. [`Definition`] is what
//! it means.
//!
//! ```
//! use ferrule_kore::Definition;
//!
//! let lamp = r"[]
//!     module LAMP
//!       sort Lamp{} []
//!       symbol on{}() : Lamp{} [constructor{}()]
//!     endmodule []";
//! let definition = Definition::from_kore("lamp.kore", lamp)?;
//!
//! let mut store = definition.new_store();
//! let on = definition.parse_term(&mut store, "program", "on{}()")?;
//! assert_eq!(definition.print(&store, on).to_string(), "on{}()");
//! # Ok::<(), ferrule_kore::Error>(())
//! ```

mod attributes;
mod axioms;
mod definition;
mod error;
mod from_kore;
mod lexer;
mod load;
mod names;
mod parser;
mod printer;
pub mod syntax;
mod to_kore;

pub use definition::{
    CollectionSymbols, Definition, Origin, Role, Rule, RuleKind, Sort, SortKind, Symbol, Writer,
};
pub use error::Error;
pub use lexer::unquote;
pub use names::{encode, readable, readable_sort};
pub use printer::quote;
