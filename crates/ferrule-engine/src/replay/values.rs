//! The values of a recording: what they are, where they come from, and what is asked about them.

use ferrule_term::{Int, SortId, Store, SymbolId, TermId, View};

/// An integer or a term in a recording.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Operand {
    /// The value with this number. The first ones are those in the holes at the start.
    Value(u32),
    Known(i64),
    KnownTerm(TermId),
}

/// What a value is in the run that is recorded. An integer is either: as long as nobody computes
/// with it, it is a term like all others.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Now {
    Integer(i64),
    Term(TermId),
    /// It can't be computed, or not as a small integer.
    Nothing,
}

/// What makes a new integer out of two.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Operation {
    Add,
    Sub,
    Mul,
    Tdiv,
    Tmod,
    Ediv,
    Emod,
    And,
    Or,
    Xor,
    Min,
    Max,
}

impl Operation {
    pub(super) fn of(hook: &str) -> Option<Operation> {
        Some(match hook {
            "INT.add" => Operation::Add,
            "INT.sub" => Operation::Sub,
            "INT.mul" => Operation::Mul,
            "INT.tdiv" => Operation::Tdiv,
            "INT.tmod" => Operation::Tmod,
            "INT.ediv" => Operation::Ediv,
            "INT.emod" => Operation::Emod,
            "INT.and" => Operation::And,
            "INT.or" => Operation::Or,
            "INT.xor" => Operation::Xor,
            "INT.min" => Operation::Min,
            "INT.max" => Operation::Max,
            _ => return None,
        })
    }

    /// The result, unless it is too large or there is none.
    #[inline]
    pub(super) fn compute(self, a: i64, b: i64) -> Option<i64> {
        match self {
            Operation::Add => a.checked_add(b),
            Operation::Sub => a.checked_sub(b),
            Operation::Mul => a.checked_mul(b),
            Operation::Tdiv => a.checked_div(b),
            Operation::Tmod => a.checked_rem(b),
            Operation::Ediv => a.checked_div_euclid(b),
            Operation::Emod => a.checked_rem_euclid(b),
            Operation::And => Some(a & b),
            Operation::Or => Some(a | b),
            Operation::Xor => Some(a ^ b),
            Operation::Min => Some(a.min(b)),
            Operation::Max => Some(a.max(b)),
        }
    }

    pub(super) fn divides(self) -> bool {
        matches!(self, Operation::Tdiv | Operation::Tmod | Operation::Ediv | Operation::Emod)
    }
}

/// What kind of constant a term is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Constant {
    /// An integer that is small enough to compute with.
    Integer,
    /// An integer that is too large for that.
    Wide,
    Text,
    Bytes,
}

impl Constant {
    pub(super) fn of(store: &Store, term: TermId) -> Option<Constant> {
        Some(match store.view(term) {
            View::Int(Int::Small(_)) => Constant::Integer,
            View::Int(Int::Big(_)) => Constant::Wide,
            View::String(_) => Constant::Text,
            View::Bytes(_) => Constant::Bytes,
            _ => return None,
        })
    }
}

/// Something that the run depended on. The same steps follow only if it has the same answer again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Check {
    pub(super) question: Question,
    pub(super) answer: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Question {
    Equal(Operand, Operand),
    Less(Operand, Operand),
    /// Whether two terms are the same.
    Same(Operand, Operand),
    /// Whether a term is this symbol applied to something.
    Symbol(Operand, SymbolId),
    /// Whether a map has a key.
    Has(Operand, Operand),
    /// Whether a term is a constant of this kind.
    Is(Operand, Constant),
    /// Whether a computed value has a result, which is small enough.
    Fits(Operand),
}

impl Question {
    /// What it is about.
    pub(super) fn needs(&self) -> impl Iterator<Item = Operand> + use<> {
        let mut own = *self;
        own.needs_mut().map(|operand| *operand).collect::<Vec<Operand>>().into_iter()
    }

    /// The same, to change it.
    pub(super) fn needs_mut(&mut self) -> impl Iterator<Item = &mut Operand> {
        let (a, b) = match self {
            Question::Equal(a, b)
            | Question::Less(a, b)
            | Question::Same(a, b)
            | Question::Has(a, b) => (a, Some(b)),
            Question::Symbol(a, _) | Question::Is(a, _) | Question::Fits(a) => (a, None),
        };
        std::iter::once(a).chain(b)
    }
}

/// A built-in operation, and what it needs to know besides its arguments.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) struct Called {
    pub(super) hook: &'static str,
    pub(super) sort: SortId,
    pub(super) width: u32,
}

/// Where a value comes from.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(super) enum Origin {
    /// It is in a hole at the start.
    Hole,
    Computed(Operation, [Operand; 2]),
    /// The result of a built-in operation on terms.
    Called(Called, Vec<Operand>),
    /// An argument of another term.
    Argument([Operand; 1], u32),
    /// The integer that a term is.
    Integer([Operand; 1]),
    /// The term for an integer.
    Term([Operand; 1]),
    /// A symbol applied to other terms.
    Built(SymbolId, Vec<Operand>),
    /// The value of a key in a map.
    Got([Operand; 2]),
    /// A map with a new value for a key.
    Put([Operand; 3]),
    /// A map without a key.
    Taken([Operand; 2]),
    /// How many items or entries something has.
    Size([Operand; 1]),
    /// An item of a list, counted from the end if the number is negative.
    Item([Operand; 1], i32),
    /// A list without so many items at each end.
    Range([Operand; 1], u32, u32),
    /// Items put together. If there is a `middle`, the last one of so many parts is a list itself.
    Joined {
        sort: SortId,
        parts: Vec<Operand>,
        middle: Option<usize>,
    },
}

impl Origin {
    /// The values that it needs.
    pub(super) fn needs(&self) -> &[Operand] {
        match self {
            Origin::Hole => &[],
            Origin::Computed(_, both) | Origin::Got(both) | Origin::Taken(both) => both,
            Origin::Argument(one, _)
            | Origin::Integer(one)
            | Origin::Term(one)
            | Origin::Size(one)
            | Origin::Item(one, _)
            | Origin::Range(one, ..) => one,
            Origin::Put(all) => all,
            Origin::Called(_, parts) | Origin::Built(_, parts) | Origin::Joined { parts, .. } => {
                parts
            }
        }
    }

    /// The same, to change them.
    pub(super) fn needs_mut(&mut self) -> &mut [Operand] {
        match self {
            Origin::Hole => &mut [],
            Origin::Computed(_, both) | Origin::Got(both) | Origin::Taken(both) => both,
            Origin::Argument(one, _)
            | Origin::Integer(one)
            | Origin::Term(one)
            | Origin::Size(one)
            | Origin::Item(one, _)
            | Origin::Range(one, ..) => one,
            Origin::Put(all) => all,
            Origin::Called(_, parts) | Origin::Built(_, parts) | Origin::Joined { parts, .. } => {
                parts
            }
        }
    }
}
