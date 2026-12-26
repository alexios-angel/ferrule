//! A language definition as data, and KORE, the text format in which K writes one down.
//!
//! [`syntax`] parses and prints KORE as text, without asking what it means.

mod error;
mod lexer;
mod parser;
mod printer;
pub mod syntax;

pub use error::Error;
