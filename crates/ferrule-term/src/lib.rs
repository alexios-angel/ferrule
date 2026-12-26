//! Terms, the values inside them, and the [`Store`] that keeps each one once.
//!
//! A term is a number that points into a store. Every distinct term is stored once, so comparing
//! two terms of one store is comparing two numbers. Terms never change: an "update" makes a new
//! term that shares its unchanged parts with the old one.

mod content;
mod id;
mod map;
mod store;

pub use content::{Bits, Collection, Int, View};
pub use id::{SortId, SymbolId, TermId};
pub use store::Store;
