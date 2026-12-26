/// The number of a term in its [`Store`](crate::Store).
///
/// Two terms of one store are equal exactly when their numbers are. A number means nothing without
/// its store.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct TermId(pub u32);

impl TermId {
    /// The Boolean `false`, which has the same number in every store.
    pub const FALSE: TermId = TermId(0);
    /// The Boolean `true`, which has the same number in every store.
    pub const TRUE: TermId = TermId(1);

    /// The Boolean with this value.
    pub fn from_bool(value: bool) -> TermId {
        if value { TermId::TRUE } else { TermId::FALSE }
    }
}

/// The number of a symbol in its definition.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SymbolId(pub u32);

/// The number of a sort in its definition.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SortId(pub u32);
