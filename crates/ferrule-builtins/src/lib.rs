//! The operations that are built into the engine, in one table.
//!
//! Each file holds the operations of one K module. To add an operation, add one entry to the table
//! in its file, and a case to `tests/operations.rs`. If it is one of K's own, `tests/k/record.py`
//! asks the real K about it, and a test in the engine compares both.

mod bits;
mod bool;
mod bytes;
mod call;
mod float;
mod int;
mod kequal;
mod list;
mod map;
mod memory;
mod mint;
mod set;
mod string;
mod term;

pub use call::{Call, Outcome, Problem};

/// A built-in operation.
pub struct Builtin {
    /// The name that a definition calls it by, such as `INT.add`.
    pub hook: &'static str,
    /// How many arguments it takes.
    pub args: usize,
    /// Computes it.
    pub run: fn(&mut Call) -> Outcome,
}

const TABLES: &[&[Builtin]] = &[
    bits::TABLE,
    bool::TABLE,
    bytes::TABLE,
    float::TABLE,
    int::TABLE,
    kequal::TABLE,
    list::TABLE,
    map::TABLE,
    memory::TABLE,
    mint::TABLE,
    set::TABLE,
    string::TABLE,
    term::TABLE,
];

/// Every built-in operation.
pub fn all() -> impl Iterator<Item = &'static Builtin> {
    TABLES.iter().copied().flatten()
}

/// The operation with this name.
pub fn find(hook: &str) -> Option<&'static Builtin> {
    all().find(|builtin| builtin.hook == hook)
}
