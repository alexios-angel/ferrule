//! Decisions: what a rule asks about a term.

use super::Machine;
use crate::code::{Pc, Register, Shape, Table};
use crate::run::Stop;
use ferrule_builtins::Call;
use ferrule_term::{Collection, SortId, Store, SymbolId, TermId, View};

/// A place where another entry of a map or a set can be tried.
pub(super) struct Choice {
    /// Where its entries start.
    pub(super) entries: usize,
    pub(super) to: Register,
    pub(super) then: Pc,
    pub(super) otherwise: Pc,
}

impl Machine<'_> {
    /// Copies some terms into registers.
    fn set_all(&mut self, to: Register, terms: impl Fn(&Store) -> &[TermId]) {
        let start = self.base + to as usize;
        let terms = terms(self.store);
        self.stack[start..][..terms.len()].copy_from_slice(terms);
    }

    /// Stops if a term isn't known, because then nothing can be said about its form. An unknown
    /// integer has no parts either, so it is no reason to stop.
    pub(super) fn known(&self, register: Register) -> Result<View<'_>, Stop> {
        let term = self.get(register);
        match self.store.view(term) {
            View::Unknown { sort, .. } if !self.engine.definition().sort(sort).kind.is_value() => {
                Err(Stop::Unknown(term))
            }
            view => Ok(view),
        }
    }

    pub(super) fn symbol(
        &mut self,
        term: Register,
        table: u32,
        to: Register,
    ) -> Result<Option<Pc>, Stop> {
        let View::App { symbol, .. } = self.known(term)? else { return Ok(None) };
        let Table::Symbols(first, places) = &self.code.tables[table as usize] else {
            unreachable!("the compiler made a table of symbols")
        };
        let place = symbol.0.checked_sub(*first).and_then(|at| places.get(at as usize));
        let Some(&place) = place.filter(|&&place| place != 0) else { return Ok(None) };
        self.arguments(term, to);
        Ok(Some(place))
    }

    pub(super) fn one_symbol(
        &mut self,
        term: Register,
        wanted: SymbolId,
        to: Register,
    ) -> Result<bool, Stop> {
        let found = matches!(self.known(term)?, View::App { symbol, .. } if symbol == wanted);
        if found {
            self.arguments(term, to);
        }
        Ok(found)
    }

    fn arguments(&mut self, term: Register, to: Register) {
        let term = self.get(term);
        self.set_all(to, |store| match store.view(term) {
            View::App { args, .. } => args,
            _ => unreachable!("the caller has checked it"),
        });
    }

    pub(super) fn value_in(&mut self, term: Register, table: u32) -> Result<Option<Pc>, Stop> {
        let term = self.get(term);
        let term = self.decide(term).map_or(term, TermId::from_bool);
        let Table::Values(places) = &self.code.tables[table as usize] else {
            unreachable!("the compiler made a table of values")
        };
        match places.binary_search_by_key(&term, |&(value, _)| value) {
            Ok(at) => Ok(Some(places[at].1)),
            Err(_) => {
                let maybe = places.iter().any(|&(value, _)| self.store.may_be_equal(term, value));
                if maybe { Err(Stop::Unknown(term)) } else { Ok(None) }
            }
        }
    }

    pub(super) fn same(&self, a: Register, b: Register) -> Result<bool, Stop> {
        let (a, b) = (self.get(a), self.get(b));
        if a != b && self.store.may_be_equal(a, b) {
            let unknown = if self.store.has_unknowns(a) { a } else { b };
            return Err(Stop::Unknown(unknown));
        }
        Ok(a == b)
    }

    pub(super) fn has_sort(&self, term: Register, wanted: SortId) -> Result<bool, Stop> {
        let term = self.get(term);
        let definition = self.engine.definition();
        let sort = definition.sort_of(self.store, term);
        if definition.is_subsort(sort, wanted) {
            return Ok(true);
        }
        // An unknown may turn out to be of any sort below its own.
        if matches!(self.store.view(term), View::Unknown { .. })
            && definition.have_common_subsort(wanted, sort)
        {
            return Err(Stop::Unknown(term));
        }
        Ok(false)
    }

    /// An operation on a map or a list of which something isn't known. If that can't be computed, the
    /// run stops because of the term `unknown`.
    pub(super) fn part(
        &mut self,
        hook: &'static str,
        args: &[TermId],
        unknown: TermId,
    ) -> Result<TermId, Stop> {
        let Some(unknowns) = self.unknowns.as_mut() else { return Err(Stop::Unknown(unknown)) };
        let sort = self.engine.definition().sort_of(self.store, args[0]);
        let names = self.engine.names();
        let mut call = Call { store: self.store, args, sort, width: 0, names };
        unknowns.part(hook, &mut call).map_err(|_| Stop::Unknown(unknown))
    }

    /// Whether a map or a list, of which something isn't known, has this size. If `hook` says so, it
    /// may also be larger.
    fn compare_size(
        &mut self,
        [size, compare]: [&'static str; 2],
        term: TermId,
        wanted: usize,
    ) -> Result<bool, Stop> {
        let size = self.part(size, &[term], term)?;
        let wanted = i64::try_from(wanted).expect("a pattern is short");
        let wanted = self.store.small_int(wanted);
        Ok(self.part(compare, &[size, wanted], term)? == TermId::TRUE)
    }

    /// Whether this is an unknown list, set or map.
    pub(super) fn is_unknown(&self, term: TermId) -> bool {
        matches!(self.store.view(term), View::Unknown { .. })
    }

    /// Like `items`, for a list that isn't known.
    fn unknown_items(&mut self, list: TermId, shape: Shape, to: Register) -> Result<bool, Stop> {
        let (front, back) = (i64::from(shape.front), i64::from(shape.back));
        let compare = if shape.exact { "INT.eq" } else { "INT.ge" };
        let wanted = shape.front as usize + shape.back as usize;
        if !self.compare_size(["LIST.size", compare], list, wanted)? {
            return Ok(false);
        }
        for (place, to) in (0..front).chain(-back..0).zip(to..) {
            let place = self.store.small_int(place);
            let item = self.part("LIST.get", &[list, place], list)?;
            self.set(to, item);
        }
        Ok(true)
    }

    pub(super) fn items(
        &mut self,
        list: Register,
        shape: Shape,
        to: Register,
    ) -> Result<bool, Stop> {
        if self.is_unknown(self.get(list)) {
            return self.unknown_items(self.get(list), shape, to);
        }
        let View::List { items, .. } = self.known(list)? else { return Ok(false) };
        let (length, front, back) = (items.len(), shape.front as usize, shape.back as usize);
        if length < front + back || (shape.exact && length != front + back) {
            return Ok(false);
        }
        let list = self.get(list);
        self.set_all(to, |store| &list_items(store, list)[..front]);
        self.set_all(to + u32::from(shape.front), |store| {
            &list_items(store, list)[length - back..]
        });
        Ok(true)
    }

    /// The map or the set in a register, or nothing if something else is there.
    fn collection(&self, register: Register) -> Result<Option<Collection>, Stop> {
        Ok(match self.known(register)? {
            View::Set(collection) | View::Map(collection) => Some(collection),
            _ => None,
        })
    }

    pub(super) fn has_size(&mut self, map: Register, size: u32) -> Result<bool, Stop> {
        if self.is_unknown(self.get(map)) {
            return self.compare_size(["MAP.size", "INT.eq"], self.get(map), size as usize);
        }
        let Some(collection) = self.collection(map)? else { return Ok(false) };
        // Two unknown items may turn out to be the same one, so a set can still get smaller. The
        // keys of a map are known to be different.
        let map = self.get(map);
        if matches!(self.store.view(map), View::Set(_))
            && (1..=collection.size).contains(&size)
            && collection.size > 1
            && self.store.has_unknown_keys(collection)
        {
            return Err(Stop::Unknown(map));
        }
        Ok(collection.size == size)
    }

    /// Like `lookup`, for a map or a key that isn't known.
    fn unknown_lookup(
        &mut self,
        [map, key]: [TermId; 2],
        to: Register,
        unknown: TermId,
    ) -> Result<bool, Stop> {
        let found = self.part("MAP.in_keys", &[key, map], unknown)? == TermId::TRUE;
        if found {
            let value = self.part("MAP.lookup", &[map, key], unknown)?;
            self.set(to, value);
        }
        Ok(found)
    }

    pub(super) fn lookup(
        &mut self,
        map: Register,
        key: Register,
        to: Register,
    ) -> Result<bool, Stop> {
        if self.is_unknown(self.get(map)) {
            let (map, key) = (self.get(map), self.get(key));
            let unknown = if self.store.has_unknowns(key) { key } else { map };
            return self.unknown_lookup([map, key], to, unknown);
        }
        let Some(collection) = self.collection(map)? else { return Ok(false) };
        let key = self.get(key);
        let Some(value) = self.store.get(collection, key) else {
            // An unknown key could be any other, so "it isn't there" would be a guess.
            if collection.size > 0 && self.store.has_unknowns(key) {
                return self.unknown_lookup([self.get(map), key], to, key);
            }
            if self.store.has_unknown_keys(collection) {
                return self.unknown_lookup([self.get(map), key], to, self.get(map));
            }
            return Ok(false);
        };
        self.set(to, value);
        Ok(true)
    }

    /// Remembers every entry of a map or a set, to be tried one after the other.
    pub(super) fn choose(&mut self, map: Register, choice: Choice) -> Result<(), Stop> {
        if let Some(collection) = self.collection(map)? {
            let entries = self.store.entries(collection).into_iter().rev();
            self.entries.extend(entries.flat_map(|(key, value)| [value, key]));
        }
        self.choices.push(choice);
        Ok(())
    }

    /// Puts the next entry of the last choice into its registers.
    pub(super) fn next_choice(&mut self) -> Pc {
        let choice = self.choices.last().expect("the compiler puts a choice there first");
        let (to, then) = (choice.to, choice.then);
        if self.entries.len() == choice.entries {
            let otherwise = choice.otherwise;
            self.choices.pop();
            return otherwise;
        }
        let key = self.entries.pop().expect("there is an entry left");
        let value = self.entries.pop().expect("a key has a value");
        self.set(to, key);
        self.set(to + 1, value);
        then
    }

    pub(super) fn drop_choices(&mut self, height: usize) {
        if let Some(first) = self.choices.get(height) {
            self.entries.truncate(first.entries);
            self.choices.truncate(height);
        }
    }
}

fn list_items(store: &Store, list: TermId) -> &[TermId] {
    match store.view(list) {
        View::List { items, .. } => items,
        _ => unreachable!("the caller has checked it"),
    }
}
