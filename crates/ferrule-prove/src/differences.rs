//! What has to be equal for two configurations to be the same.

use ferrule_term::{Collection, SortId, Store, TermId, View};

/// The sorts of the two kinds of value that Z3 is asked about.
#[derive(Clone, Copy)]
pub(crate) struct Sorts {
    pub(crate) ints: SortId,
    pub(crate) booleans: SortId,
}

impl Sorts {
    /// The sort of an integer or a Boolean, known or not. None for anything else.
    pub(crate) fn of(self, store: &Store, term: TermId) -> Option<SortId> {
        match store.view(term) {
            View::Int(_) => Some(self.ints),
            View::Bool(_) => Some(self.booleans),
            View::Unknown { sort, .. } => {
                Some(sort).filter(|sort| [self.ints, self.booleans].contains(sort))
            }
            _ => None,
        }
    }
}

/// Why two terms aren't the same.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Unlike {
    /// Whatever the unknowns are.
    Never,
    /// They may be the same for some values of the unknowns, but nobody can say for which.
    Unclear,
}

/// The pairs of integers and Booleans that have to be equal for two terms to be the same. `bind`
/// is asked first about two parts that aren't numbers and aren't the same. It says whether they
/// are to be taken as equal.
pub(crate) fn differences(
    store: &Store,
    sorts: Sorts,
    a: TermId,
    b: TermId,
    bind: &mut dyn FnMut(TermId, TermId) -> bool,
) -> Result<Vec<(TermId, TermId)>, Unlike> {
    let mut open = vec![(a, b)];
    let mut pairs = Vec::new();
    while let Some((a, b)) = open.pop() {
        if a == b || bind(a, b) {
            continue;
        }
        if !store.may_be_equal(a, b) {
            return Err(Unlike::Never);
        }
        let own = [a, b].map(|term| sorts.of(store, term));
        if own[0].is_some() && own[0] == own[1] {
            pairs.push((a, b));
            continue;
        }
        match (store.view(a), store.view(b)) {
            // They have the same symbol or the same length, since they can be equal.
            (View::App { args: a, .. }, View::App { args: b, .. })
            | (View::List { items: a, .. }, View::List { items: b, .. }) => {
                open.extend(a.iter().copied().zip(b.iter().copied()).rev());
            }
            (View::Map(a), View::Map(b)) => open.extend(entries(store, a, b)?),
            _ => return Err(Unlike::Unclear),
        }
    }
    Ok(pairs)
}

/// The values of the same keys in two maps of the same size.
fn entries(store: &Store, a: Collection, b: Collection) -> Result<Vec<(TermId, TermId)>, Unlike> {
    let missing = if store.has_unknown_keys(a) || store.has_unknown_keys(b) {
        Unlike::Unclear
    } else {
        Unlike::Never
    };
    let value = |(key, value)| store.get(b, key).map(|other| (value, other)).ok_or(missing);
    store.entries(a).into_iter().map(value).collect()
}
