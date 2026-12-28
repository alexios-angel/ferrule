//! A language definition as data, and KORE, the text format in which K writes one down.
//!
//! [`syntax`] parses and prints KORE as text, without asking what it means. [`Definition`] is what
//! it means.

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
    CollectionSymbols, Definition, Origin, Role, Rule, RuleKind, Sort, SortKind, Symbol,
};
pub use error::Error;
pub use lexer::unquote;
pub use names::{encode, readable, readable_sort};
pub use printer::quote;
