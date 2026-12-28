//! Which sorts belong to which.

use super::SortId;
use crate::source::number;
use std::collections::HashSet;
use std::hash::Hash;
use std::sync::Arc;

/// Everything that can be reached from a start, itself included.
pub(crate) fn reachable<T: Copy + Eq + Hash, I: IntoIterator<Item = T>>(
    start: T,
    next: impl Fn(T) -> I,
) -> HashSet<T> {
    let mut found = HashSet::new();
    let mut open = vec![start];
    while let Some(here) = open.pop() {
        if found.insert(here) {
            open.extend(next(here));
        }
    }
    found
}

/// Which sorts belong to which.
#[derive(Clone, Default)]
pub(crate) struct Order {
    /// For each sort, the ones below it, itself included.
    below: Arc<Vec<HashSet<SortId>>>,
}

impl Order {
    pub(crate) fn new(count: usize, pairs: impl IntoIterator<Item = (SortId, SortId)>) -> Order {
        let mut direct = vec![Vec::new(); count];
        for (small, large) in pairs {
            direct[large.0 as usize].push(small);
        }
        let next = |sort: SortId| direct[sort.0 as usize].iter().copied();
        let below = (0..count).map(|sort| reachable(SortId(number(sort)), next));
        let mut below: Vec<HashSet<SortId>> = below.collect();
        // Every sort belongs to these two.
        let all: HashSet<SortId> = (0..count).map(|sort| SortId(number(sort))).collect();
        below[SortId::ITEM.0 as usize] = &all - &HashSet::from([SortId::K]);
        below[SortId::K.0 as usize] = all;
        Order { below: Arc::new(below) }
    }

    /// Whether every term of the first sort is one of the second.
    pub(crate) fn is_below(&self, small: SortId, large: SortId) -> bool {
        self.below[large.0 as usize].contains(&small)
    }

    pub(crate) fn below(&self, sort: SortId) -> &HashSet<SortId> {
        &self.below[sort.0 as usize]
    }
}
