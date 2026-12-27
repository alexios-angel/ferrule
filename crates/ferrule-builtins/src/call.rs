//! What an operation gets, and what it can answer.

use ferrule_term::{Bits, Collection, Int, SortId, Store, SymbolId, TermId, View};
use num_bigint::{BigInt, Sign};

/// An application of a built-in operation.
pub struct Call<'a> {
    /// Where the arguments are, and where the result goes.
    pub store: &'a mut Store,
    /// The arguments, as many as the table says. One of the wrong sort counts as unknown.
    pub args: &'a [TermId],
    /// The sort of the result.
    pub sort: SortId,
    /// The number of bits of the result, if it is a machine integer.
    pub width: u32,
    /// The name of each symbol, for operations that take a constructor such as `signedBytes`.
    pub names: &'a [String],
}

/// A result, or why there is none.
pub type Outcome = Result<TermId, Problem>;

/// Why an operation has no result.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Problem {
    /// It isn't defined for these arguments, such as a division by zero.
    Undefined,
    /// It depends on something that isn't known.
    Unknown,
    /// The same, but this Boolean would decide it. Only operations on unknown values say so.
    Depends(TermId),
    /// The result would fill the memory, such as 2 to the power of 2^40.
    TooLarge,
}

/// The largest number of bits or items that one operation may make at once.
const LARGEST: u64 = 1 << 27;

/// The most multiplications of two digits that one operation may take. That is a few seconds.
const LONGEST: u64 = 1 << 32;

impl<'a> Call<'a> {
    pub(crate) fn view(&self, index: usize) -> View<'_> {
        self.store.view(self.args[index])
    }

    pub(crate) fn bool(&self, index: usize) -> Result<bool, Problem> {
        match self.view(index) {
            View::Bool(value) => Ok(value),
            _ => Err(Problem::Unknown),
        }
    }

    pub(crate) fn int(&self, index: usize) -> Result<Int<'_>, Problem> {
        match self.view(index) {
            View::Int(value) => Ok(value),
            _ => Err(Problem::Unknown),
        }
    }

    /// A number of items, given as an integer or as a machine integer without a sign. There is none
    /// if it is too large for `usize`.
    fn number(&self, index: usize) -> Result<Option<usize>, Problem> {
        match self.view(index) {
            View::Int(value) => not_negative(&value.to_big()),
            View::Bits(value) => Ok(usize::try_from(value.unsigned()).ok()),
            _ => Err(Problem::Unknown),
        }
    }

    /// A place in something. A number that is too large for `usize` is outside of everything.
    pub(crate) fn place(&self, index: usize) -> Result<usize, Problem> {
        self.number(index)?.ok_or(Problem::Undefined)
    }

    /// How long the result has to be. One that doesn't fit into the memory would still be defined.
    pub(crate) fn length(&self, index: usize) -> Result<usize, Problem> {
        let length = self.number(index)?.ok_or(Problem::TooLarge)?;
        check_size(length as u64)?;
        Ok(length)
    }

    pub(crate) fn name(&self, symbol: SymbolId) -> &'a str {
        &self.names[symbol.0 as usize]
    }

    pub(crate) fn bits(&self, index: usize) -> Result<Bits<'_>, Problem> {
        match self.view(index) {
            View::Bits(value) => Ok(value),
            _ => Err(Problem::Unknown),
        }
    }

    pub(crate) fn string(&self, index: usize) -> Result<&str, Problem> {
        match self.view(index) {
            View::String(value) => Ok(value),
            _ => Err(Problem::Unknown),
        }
    }

    pub(crate) fn bytes(&self, index: usize) -> Result<&[u8], Problem> {
        match self.view(index) {
            View::Bytes(value) => Ok(value),
            _ => Err(Problem::Unknown),
        }
    }

    pub(crate) fn list(&self, index: usize) -> Result<&[TermId], Problem> {
        match self.view(index) {
            View::List { items, .. } => Ok(items),
            _ => Err(Problem::Unknown),
        }
    }

    pub(crate) fn set(&self, index: usize) -> Result<Collection, Problem> {
        match self.view(index) {
            View::Set(set) => Ok(set),
            _ => Err(Problem::Unknown),
        }
    }

    pub(crate) fn map(&self, index: usize) -> Result<Collection, Problem> {
        match self.view(index) {
            View::Map(map) => Ok(map),
            _ => Err(Problem::Unknown),
        }
    }

    /// The Boolean `value`.
    pub(crate) fn answer(&self, value: bool) -> Outcome {
        Ok(TermId::from_bool(value))
    }

    /// The length of something as an integer.
    pub(crate) fn count(&mut self, length: usize) -> Outcome {
        Ok(self.store.int(&BigInt::from(length)))
    }

    /// The length of something as a machine integer.
    pub(crate) fn count_bits(&mut self, length: usize) -> Outcome {
        Ok(self.store.wrap(self.width, &BigInt::from(length)))
    }

    /// Whether `term` is certainly not among the unequal terms next to it: an unknown could turn
    /// out to be any of them.
    pub(crate) fn is_certain(
        &self,
        terms: impl IntoIterator<Item = TermId>,
    ) -> Result<(), Problem> {
        if terms.into_iter().any(|term| self.store.has_unknowns(term)) {
            return Err(Problem::Unknown);
        }
        Ok(())
    }
}

/// A number that may not be negative. There is none if it is too large for `usize`.
pub(crate) fn not_negative(value: &BigInt) -> Result<Option<usize>, Problem> {
    if value.sign() == Sign::Minus {
        return Err(Problem::Undefined);
    }
    Ok(usize::try_from(value).ok())
}

/// Refuses a result with too many bits or items, before it is made.
pub(crate) fn check_size(size: u64) -> Result<(), Problem> {
    if size > LARGEST { Err(Problem::TooLarge) } else { Ok(()) }
}

/// Refuses an operation that takes too long, because nobody can interrupt it. It goes over every
/// combination of the 64-bit digits in numbers with so many bits.
pub(crate) fn check_work<const N: usize>(bits: [u64; N]) -> Result<(), Problem> {
    let work = bits.iter().fold(1u64, |work, bits| work.saturating_mul(bits.div_ceil(64)));
    if work > LONGEST { Err(Problem::TooLarge) } else { Ok(()) }
}
