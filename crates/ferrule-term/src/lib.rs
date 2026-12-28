//! Terms, the values inside them, and the [`Store`] that keeps each one once.
//!
//! A term is a number that points into a store. Every distinct term is stored once, so comparing
//! two terms of one store is comparing two numbers. Terms never change: an "update" makes a new
//! term that shares its unchanged parts with the old one.
//!
//! ```
//! use ferrule_term::{Store, SymbolId, View};
//!
//! let mut store = Store::new();
//! let one = store.small_int(1);
//! let pair = store.app(SymbolId(0), &[one, one]);
//!
//! // The same content is the same term.
//! assert_eq!(store.app(SymbolId(0), &[one, one]), pair);
//! // A view shows what is in it.
//! assert!(matches!(store.view(pair), View::App { args, .. } if args == [one, one]));
//! ```

mod content;
mod id;
mod store;

pub use content::{Bits, Collection, Int, View};
pub use id::{SortId, SymbolId, TermId};
pub use store::Store;
