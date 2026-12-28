//! Building terms from the parts on the stack.

use super::Machine;
use crate::code::{Register, Shape};
use crate::run::{Limit, Stop};
use ferrule_builtins::{Builtin, Call, Problem};
use ferrule_term::{Collection, SortId, SymbolId, TermId, View};

impl Machine<'_> {
    /// Builds a term from the arguments on the stack, and takes them away.
    pub(super) fn build(&mut self, symbol: SymbolId, count: u32) -> TermId {
        let args = self.stack.len() - count as usize;
        let term = self.store.app(symbol, &self.stack[args..]);
        self.stack.truncate(args);
        term
    }

    /// The items of a list that a pattern didn't take.
    pub(super) fn middle(&mut self, list: Register, shape: Shape) -> Result<TermId, Stop> {
        let term = self.get(list);
        if self.is_unknown(term) {
            let ends = [shape.front, shape.back].map(|end| self.store.small_int(end.into()));
            return self.part("LIST.range", &[term, ends[0], ends[1]], term);
        }
        let View::List { sort, items } = self.known(list)? else {
            unreachable!("`Items` has checked that this is a list")
        };
        let items = items[shape.front as usize..items.len() - shape.back as usize].to_vec();
        Ok(self.store.list(sort, &items))
    }

    pub(super) fn list(&mut self, sort: SortId, count: u32, lists: u64) -> Result<(), Stop> {
        let start = self.stack.len() - count as usize;
        let is_list = |place: usize| lists >> (count as usize - 1 - place) & 1 != 0;
        let unknown = |(place, &part): (usize, &TermId)| is_list(place) && self.is_unknown(part);
        if self.stack[start..].iter().enumerate().any(unknown) {
            return self.join(sort, start, is_list);
        }
        let mut items = Vec::with_capacity(count as usize);
        for (place, &part) in self.stack[start..].iter().enumerate() {
            if !is_list(place) {
                items.push(part);
                continue;
            }
            match self.store.view(part) {
                View::List { items: more, .. } => items.extend_from_slice(more),
                _ => return Err(Stop::Unknown(part)),
            }
        }
        self.stack.truncate(start);
        let list = self.store.list(sort, &items);
        self.stack.push(list);
        Ok(())
    }

    /// Puts the parts of a list together, some of which aren't known.
    fn join(
        &mut self,
        sort: SortId,
        start: usize,
        is_list: impl Fn(usize) -> bool,
    ) -> Result<(), Stop> {
        let mut list = self.store.list(sort, &[]);
        for (place, part) in self.stack.split_off(start).into_iter().enumerate() {
            let next = if is_list(place) { part } else { self.store.list(sort, &[part]) };
            list = self.part("LIST.concat", &[list, next], part)?;
        }
        self.stack.push(list);
        Ok(())
    }

    /// Builds the current call again. Its arguments are still in the first registers.
    pub(super) fn build_call(&mut self, symbol: SymbolId, count: u32) -> TermId {
        self.stack.truncate(self.base + count as usize);
        self.build(symbol, count)
    }

    /// Takes the map or the set from the top of the stack that the next instruction changes.
    fn pop_collection(&mut self) -> Result<Collection, Stop> {
        let term = self.pop();
        match self.store.view(term) {
            View::Map(collection) | View::Set(collection) => Ok(collection),
            _ => Err(Stop::Unknown(term)),
        }
    }

    pub(super) fn insert(&mut self, fresh: bool) -> Result<(), Stop> {
        let (value, key, term) = (self.pop(), self.pop(), self.pop());
        let map = match self.store.view(term) {
            View::Map(map) if fresh && self.store.get(map, key).is_some() => {
                // Two maps with a common key can't be put together.
                return Err(Stop::Undefined(key));
            }
            View::Map(map) if !fresh || self.certainly_new(map, key).is_ok() => map,
            view => {
                let unknown = if matches!(view, View::Map(_)) { key } else { term };
                if fresh && self.part("MAP.in_keys", &[key, term], unknown)? == TermId::TRUE {
                    return Err(Stop::Undefined(key));
                }
                let map = self.part("MAP.update", &[term, key, value], unknown)?;
                self.stack.push(map);
                return Ok(());
            }
        };
        let map = self.store.insert_entry(map, key, value);
        self.stack.push(map);
        Ok(())
    }

    pub(super) fn insert_item(&mut self) -> Result<(), Stop> {
        let item = self.pop();
        let set = self.pop_collection()?;
        if !self.store.contains(set, item) {
            self.certainly_new(set, item)?;
        }
        let set = self.store.insert_item(set, item);
        self.stack.push(set);
        Ok(())
    }

    /// Stops if a key that isn't in a collection could be equal to one that is.
    fn certainly_new(&self, collection: Collection, key: TermId) -> Result<(), Stop> {
        let unknown = collection.size > 0
            && (self.store.has_unknowns(key) || self.store.has_unknown_keys(collection));
        if unknown { Err(Stop::Unknown(key)) } else { Ok(()) }
    }

    pub(super) fn remove(&mut self) -> Result<(), Stop> {
        let key = self.pop();
        let term = *self.stack.last().expect("the compiler puts a collection there first");
        if self.is_unknown(term) {
            let rest = self.part("MAP.remove", &[term, key], term)?;
            self.pop();
            self.stack.push(rest);
            return Ok(());
        }
        let collection = self.pop_collection()?;
        let rest = match self.store.view(term) {
            View::Set(_) => self.store.remove_item(collection, key),
            _ => self.store.remove_entry(collection, key),
        };
        if let View::Set(rest) = self.store.view(rest) {
            // Two unknown items may turn out to be the same one, and then both of them have to go.
            // The keys of a map are known to be different.
            self.certainly_new(rest, key)?;
        }
        self.stack.push(rest);
        Ok(())
    }

    pub(super) fn builtin(
        &mut self,
        builtin: &'static Builtin,
        symbol: SymbolId,
        count: u32,
    ) -> Result<(), Stop> {
        let args = self.stack.len() - count as usize;
        let (sort, width) = self.engine.result(symbol);
        let mut call = Call {
            store: self.store,
            args: &self.stack[args..],
            sort,
            width,
            names: self.engine.names(),
        };
        let mut result = (builtin.run)(&mut call);
        if result == Err(Problem::Unknown) {
            result = self.unknown_result(builtin.hook, count as usize, sort, width);
        }
        let result = match result {
            Ok(result) => result,
            Err(Problem::TooLarge) => return Err(Stop::Limit(Limit::Memory)),
            Err(problem) => {
                let term = self.build(symbol, count);
                return Err(match problem {
                    Problem::Undefined => Stop::Undefined(term),
                    Problem::Depends(condition) => Stop::Unknown(condition),
                    _ => Stop::Unknown(term),
                });
            }
        };
        if !self.engine.definition().has_sort_for(self.store, result) {
            return Err(Stop::Unsupported(symbol));
        }
        self.stack.truncate(args);
        self.stack.push(result);
        Ok(())
    }
}
