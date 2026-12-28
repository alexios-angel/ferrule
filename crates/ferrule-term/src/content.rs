//! What a term can be, with the hash and the order of what it holds.

use crate::{SortId, SymbolId, TermId};
use num_bigint::{BigInt, BigUint, Sign};
use std::borrow::Cow;
use std::cmp::Ordering;

/// What a term is, borrowed from its store.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View<'a> {
    /// A symbol applied to its arguments.
    App {
        /// The symbol.
        symbol: SymbolId,
        /// Its arguments, in order.
        args: &'a [TermId],
    },
    /// `true` or `false`.
    Bool(bool),
    /// An integer of any size.
    Int(Int<'a>),
    /// A machine integer.
    Bits(Bits<'a>),
    /// Text.
    String(&'a str),
    /// A sequence of bytes.
    Bytes(&'a [u8]),
    /// A word of the language, such as an identifier.
    Token {
        /// The sort of the word.
        sort: SortId,
        /// The word itself, as a string term.
        text: TermId,
    },
    /// A value that isn't known. In a rule it is a variable, elsewhere an unknown input.
    Unknown {
        /// The sort of the value.
        sort: SortId,
        /// Its name, as a string term.
        name: TermId,
        /// How many bits a machine integer has; 0 for every other sort.
        width: u32,
    },
    /// A list.
    List {
        /// The sort of the list.
        sort: SortId,
        /// Its items, in order.
        items: &'a [TermId],
    },
    /// A set. [`Store::items`](crate::Store::items) gives what is in it.
    Set(Collection),
    /// A map. [`Store::entries`](crate::Store::entries) gives what is in it.
    Map(Collection),
}

/// An integer, borrowed from the store.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Int<'a> {
    /// One that fits.
    Small(i64),
    /// One that doesn't fit `Small`.
    Big(&'a BigInt),
}

impl<'a> Int<'a> {
    /// The integer, whatever its size.
    pub fn to_big(self) -> Cow<'a, BigInt> {
        match self {
            Int::Small(value) => Cow::Owned(value.into()),
            Int::Big(value) => Cow::Borrowed(value),
        }
    }
}

/// A machine integer, borrowed from the store.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Bits<'a> {
    /// How many bits it has.
    pub width: u32,
    pub(crate) value: Word<'a>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Word<'a> {
    Small(u64),
    /// Only for values that need more than 64 bits.
    Big(&'a BigUint),
}

impl Bits<'_> {
    /// The value, read as an unsigned number.
    pub fn unsigned(self) -> BigUint {
        match self.value {
            Word::Small(value) => value.into(),
            Word::Big(value) => value.clone(),
        }
    }

    /// The value, read as a signed number in two's complement.
    pub fn signed(self) -> BigInt {
        let unsigned = self.unsigned();
        let negative = self.width > 0 && unsigned.bit(u64::from(self.width) - 1);
        let value = BigInt::from(unsigned);
        if negative { value - (BigInt::from(1) << self.width) } else { value }
    }
}

/// A set or a map.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Collection {
    /// The sort of the collection.
    pub sort: SortId,
    /// How many items or entries it has.
    pub size: u32,
    /// The top of the tree that holds them. An empty collection has none, and `TermId(0)` here.
    pub(crate) root: TermId,
}

/// What one node of a store holds: a term, or a part of the tree inside a large set or map.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Content<'a> {
    Term(View<'a>),
    /// Up to 16 places. Each is empty, or holds an entry (a key and its value), or a tree below.
    Branch {
        /// One bit for each place that holds an entry.
        entries: u16,
        /// One bit for each place that holds a tree.
        branches: u16,
        /// The key and value of each entry, and after them the trees.
        items: &'a [TermId],
    },
    /// Entries whose keys have the same hash, sorted by [`Store::compare`](crate::Store::compare).
    Bucket {
        items: &'a [TermId],
    },
}

/// The bit of a mark that says "there is an unknown inside". The other 63 bits are the hash.
pub(crate) const UNKNOWN_INSIDE: u64 = 1 << 63;

/// Mixes one more word into a hash.
///
/// This is written out here, and not taken from a library, because the order in which maps are
/// walked depends on it. A new version of a library must not change any answer.
pub(crate) fn mix(hash: u64, word: u64) -> u64 {
    let product = (hash ^ word).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    product ^ (product >> 32)
}

fn mix_bytes(hash: u64, bytes: &[u8]) -> u64 {
    let mut hash = mix(hash, bytes.len() as u64);
    for chunk in bytes.chunks(8) {
        let mut word = [0; 8];
        word[..chunk.len()].copy_from_slice(chunk);
        hash = mix(hash, u64::from_le_bytes(word));
    }
    hash
}

/// A number for each kind of node. It keeps the integer 1 and the string "1" apart.
fn kind(content: &Content) -> u64 {
    match content {
        Content::Term(View::App { .. }) => 1,
        Content::Term(View::Bool(_)) => 2,
        Content::Term(View::Int(_)) => 3,
        Content::Term(View::Bits(_)) => 4,
        Content::Term(View::String(_)) => 5,
        Content::Term(View::Bytes(_)) => 6,
        Content::Term(View::Token { .. }) => 7,
        Content::Term(View::Unknown { .. }) => 8,
        Content::Term(View::List { .. }) => 9,
        Content::Term(View::Set(_)) => 10,
        Content::Term(View::Map(_)) => 11,
        Content::Branch { .. } => 12,
        Content::Bucket { .. } => 13,
    }
}

/// The hash of what a node holds besides its children.
pub(crate) fn hash_head(content: &Content) -> u64 {
    let start = mix(0x4665_7272_756C_6521, kind(content));
    match *content {
        Content::Term(View::App { symbol, args }) => {
            mix(mix(start, u64::from(symbol.0)), args.len() as u64)
        }
        Content::Term(View::Bool(value)) => mix(start, u64::from(value)),
        Content::Term(View::Int(Int::Small(value))) => mix(start, value as u64),
        Content::Term(View::Int(Int::Big(value))) => {
            let start = mix(start, u64::from(value.sign() == Sign::Minus));
            value.iter_u64_digits().fold(start, mix)
        }
        Content::Term(View::Bits(Bits { width, value })) => match value {
            Word::Small(value) => mix(mix(start, u64::from(width)), value),
            Word::Big(value) => mix_bytes(mix(start, u64::from(width)), &value.to_bytes_le()),
        },
        Content::Term(View::String(text)) => mix_bytes(start, text.as_bytes()),
        Content::Term(View::Bytes(bytes)) => mix_bytes(start, bytes),
        Content::Term(View::Token { sort, .. }) => mix(start, u64::from(sort.0)),
        Content::Term(View::Unknown { sort, width, .. }) => {
            mix(mix(start, u64::from(sort.0)), u64::from(width))
        }
        Content::Term(View::List { sort, items }) => {
            mix(mix(start, u64::from(sort.0)), items.len() as u64)
        }
        Content::Term(View::Set(Collection { sort, size, .. }))
        | Content::Term(View::Map(Collection { sort, size, .. })) => {
            mix(mix(start, u64::from(sort.0)), u64::from(size))
        }
        Content::Branch { entries, branches, .. } => {
            mix(start, u64::from(entries) << 16 | u64::from(branches))
        }
        Content::Bucket { items } => mix(start, items.len() as u64),
    }
}

impl<'a> Content<'a> {
    /// The terms that this one is made of.
    pub(crate) fn children(&'a self) -> &'a [TermId] {
        match self {
            Content::Term(View::App { args, .. }) => args,
            Content::Term(View::Token { text, .. }) => std::slice::from_ref(text),
            Content::Term(View::Unknown { name, .. }) => std::slice::from_ref(name),
            Content::Term(View::List { items, .. }) => items,
            Content::Term(View::Set(set) | View::Map(set)) if set.size > 0 => {
                std::slice::from_ref(&set.root)
            }
            Content::Branch { items, .. } | Content::Bucket { items } => items,
            _ => &[],
        }
    }

    /// The same node with other parts.
    pub(crate) fn with_children(self, children: &'a [TermId]) -> Content<'a> {
        match self {
            Content::Term(View::App { symbol, .. }) => {
                Content::Term(View::App { symbol, args: children })
            }
            Content::Term(View::Token { sort, .. }) => {
                Content::Term(View::Token { sort, text: children[0] })
            }
            Content::Term(View::Unknown { sort, width, .. }) => {
                Content::Term(View::Unknown { sort, name: children[0], width })
            }
            Content::Term(View::List { sort, .. }) => {
                Content::Term(View::List { sort, items: children })
            }
            Content::Term(View::Set(set)) if set.size > 0 => {
                Content::Term(View::Set(Collection { root: children[0], ..set }))
            }
            Content::Term(View::Map(map)) if map.size > 0 => {
                Content::Term(View::Map(Collection { root: children[0], ..map }))
            }
            Content::Branch { entries, branches, .. } => {
                Content::Branch { entries, branches, items: children }
            }
            Content::Bucket { .. } => Content::Bucket { items: children },
            without_children => without_children,
        }
    }
}

/// Compares two nodes without looking into their children.
pub(crate) fn compare_heads(a: &Content, b: &Content) -> Ordering {
    use Content::{Branch, Bucket, Term};
    let children = a.children().len().cmp(&b.children().len());
    match (a, b) {
        (Term(View::App { symbol: a, .. }), Term(View::App { symbol: b, .. })) => a.cmp(b),
        (Term(View::Bool(a)), Term(View::Bool(b))) => a.cmp(b),
        (Term(View::Int(Int::Small(a))), Term(View::Int(Int::Small(b)))) => a.cmp(b),
        (Term(View::Int(a)), Term(View::Int(b))) => a.to_big().cmp(&b.to_big()),
        (Term(View::Bits(a)), Term(View::Bits(b))) => {
            a.width.cmp(&b.width).then_with(|| a.unsigned().cmp(&b.unsigned()))
        }
        (Term(View::String(a)), Term(View::String(b))) => a.cmp(b),
        (Term(View::Bytes(a)), Term(View::Bytes(b))) => a.cmp(b),
        (Term(View::Token { sort: a, .. }), Term(View::Token { sort: b, .. })) => a.cmp(b),
        (
            Term(View::Unknown { sort: a, width: v, .. }),
            Term(View::Unknown { sort: b, width: w, .. }),
        ) => (a, v).cmp(&(b, w)),
        (Term(View::List { sort: a, .. }), Term(View::List { sort: b, .. })) => a.cmp(b),
        (Term(View::Set(a)), Term(View::Set(b))) | (Term(View::Map(a)), Term(View::Map(b))) => {
            (a.sort, a.size).cmp(&(b.sort, b.size))
        }
        (Branch { entries: a, branches: v, .. }, Branch { entries: b, branches: w, .. }) => {
            (a, v).cmp(&(b, w))
        }
        (Bucket { .. }, Bucket { .. }) => Ordering::Equal,
        _ => kind(a).cmp(&kind(b)),
    }
    .then(children)
}
