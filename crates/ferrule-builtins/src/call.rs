//! What an operation gets, and what it can answer.

use ferrule_term::{Int, SortId, Store, TermId, View};

/// An application of a built-in operation.
pub struct Call<'a> {
    /// Where the arguments are, and where the result goes.
    pub store: &'a mut Store,
    /// The arguments. The engine has checked their number and sorts.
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
    /// The result would fill the memory, such as 2 to the power of 2^40.
    TooLarge,
}

/// The largest number of bits or items that one operation may make at once.
const LARGEST: u64 = 1 << 27;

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

    /// The Boolean `value`.
    pub(crate) fn answer(&self, value: bool) -> Outcome {
        Ok(TermId::from_bool(value))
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

/// Refuses a result with too many bits or items, before it is made.
pub(crate) fn check_size(size: u64) -> Result<(), Problem> {
    if size > LARGEST { Err(Problem::TooLarge) } else { Ok(()) }
}
