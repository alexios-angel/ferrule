//! Makes one configuration out of several that differ only in their values.

use crate::explore::Side;
use crate::hooks::{Context, handle};
use crate::memory::Memory;
use crate::value::{ValueId, Values};
use ferrule_term::{SortId, Store, TermId, View};
use std::collections::HashMap;

/// What stands for several values, or for several memories.
pub trait How {
    /// One value for all of these, which have the same width.
    fn value(&mut self, values: &mut Values, all: &[ValueId]) -> ValueId;

    /// One memory for all of these.
    fn memory(&mut self, context: &mut Context, all: &[Memory]) -> Option<Memory>;
}

/// Joins some terms. `None` if they differ in more than their values.
pub fn join(
    context: &mut Context,
    side: &mut Side,
    terms: &[TermId],
    how: &mut dyn How,
) -> Option<TermId> {
    Joiner { context, side, how, done: HashMap::new() }.join(terms)
}

struct Joiner<'a, 's, 'e> {
    context: &'a mut Context,
    side: &'s mut Side<'e>,
    how: &'a mut dyn How,
    done: HashMap<Vec<TermId>, TermId>,
}

fn is_bool(store: &Store, term: TermId) -> bool {
    match store.view(term) {
        View::Bool(_) => true,
        _ => matches!(handle(store, term), Some(('b', _))),
    }
}

/// Whether something is the same for all.
fn is_alike<T: PartialEq>(all: impl IntoIterator<Item = T>) -> bool {
    let mut all = all.into_iter();
    let first = all.next();
    all.all(|other| Some(other) == first)
}

impl Joiner<'_, '_, '_> {
    fn join(&mut self, terms: &[TermId]) -> Option<TermId> {
        if is_alike(terms) && !self.side.store.has_unknowns(terms[0]) {
            return Some(terms[0]);
        }
        if let Some(&done) = self.done.get(terms) {
            return Some(done);
        }
        let result = stacker::maybe_grow(1 << 16, 1 << 20, || match self.join_values(terms) {
            Some(result) => Some(result),
            None => self.join_parts(terms),
        })?;
        self.done.insert(terms.to_vec(), result);
        Some(result)
    }

    /// Machine values, Booleans and memories.
    fn join_values(&mut self, terms: &[TermId]) -> Option<TermId> {
        let store = &self.side.store;
        let sort = self.side.engine.definition().sort_of(store, terms[0]);
        let values = terms.iter().map(|&term| self.context.value(store, term).ok());
        let Some(all) = values.collect::<Option<Vec<ValueId>>>() else {
            return self.join_memories(sort, terms);
        };
        let widths = all.iter().map(|&value| self.context.values.width(value));
        if !is_alike(widths) || !is_alike(terms.iter().map(|&term| is_bool(store, term))) {
            return None;
        }
        let is_bool = is_bool(store, terms[0]);
        let value = self.how.value(&mut self.context.values, &all);
        let store = &mut self.side.store;
        Some(match is_bool {
            true => self.context.bool_term(store, sort, value),
            false => self.context.bits_term(store, sort, value),
        })
    }

    fn join_memories(&mut self, sort: SortId, terms: &[TermId]) -> Option<TermId> {
        let (store, names) = (&self.side.store, self.side.engine.names());
        let memories = terms.iter().map(|&term| self.context.memory_of(store, names, term).ok());
        let memories = memories.collect::<Option<Vec<Memory>>>()?;
        if memories.iter().all(Memory::is_nothing) {
            return None;
        }
        let memory = self.how.memory(self.context, &memories)?;
        let index = self.context.memory_index(memory);
        Some(Context::memory_term(&mut self.side.store, sort, index))
    }

    fn join_parts(&mut self, terms: &[TermId]) -> Option<TermId> {
        let store = &self.side.store;
        let parts: Vec<Vec<TermId>> = terms.iter().map(|&term| store.parts(term)).collect();
        match store.view(terms[0]) {
            View::App { symbol, .. } => {
                let is_same = |&term: &TermId| matches!(store.view(term), View::App { symbol: other, .. } if other == symbol);
                if !terms.iter().all(is_same) {
                    return None;
                }
                let parts = self.join_all(&parts)?;
                Some(self.side.store.app(symbol, &parts))
            }
            View::List { sort, .. } => {
                let is_list = |&term: &TermId| matches!(store.view(term), View::List { .. });
                if !terms.iter().all(is_list) || !is_alike(parts.iter().map(Vec::len)) {
                    return None;
                }
                let parts = self.join_all(&parts)?;
                Some(self.side.store.list(sort, &parts))
            }
            View::Map(map) => {
                let keys = store.entries(map).into_iter().map(|(key, _)| key).collect::<Vec<_>>();
                keys.into_iter().try_fold(terms[0], |all, key| self.join_entry(all, key, terms))
            }
            _ => is_alike(terms).then(|| terms[0]),
        }
    }

    /// The first map with what stands for one of its entries.
    fn join_entry(&mut self, all: TermId, key: TermId, terms: &[TermId]) -> Option<TermId> {
        let store = &self.side.store;
        let View::Map(first) = store.view(terms[0]) else { return None };
        let value = |&term: &TermId| match store.view(term) {
            View::Map(map) if map.size == first.size => store.get(map, key),
            _ => None,
        };
        let values = terms.iter().map(value).collect::<Option<Vec<TermId>>>()?;
        let joined = self.join(&values)?;
        let View::Map(all) = self.side.store.view(all) else { return None };
        Some(self.side.store.insert_entry(all, key, joined))
    }

    fn join_all(&mut self, parts: &[Vec<TermId>]) -> Option<Vec<TermId>> {
        let join = |at: usize| {
            let all: Vec<TermId> = parts.iter().map(|parts| parts[at]).collect();
            self.join(&all)
        };
        (0..parts[0].len()).map(join).collect()
    }
}
