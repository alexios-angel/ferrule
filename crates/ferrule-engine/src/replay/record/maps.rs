//! Maps in a recording.
//!
//! The memory of a program is a map. It changes all the time, so a recording doesn't know what is in
//! it. It writes down what is read and changed. Something that is written and then read again needs no
//! look into the map, as long as it is known which keys are the same.

use super::Recording;
use crate::replay::collections::collection;
use crate::replay::stops::{Entry, Hole, Stopover};
use crate::replay::values::{Operand, Origin, Question};
use ferrule_kore::SortKind;
use ferrule_term::{SortId, Store, TermId, View};
use hashbrown::HashMap;

impl Recording<'_> {
    /// The map that a term stands for. None if it is something else.
    pub(super) fn map(&mut self, store: &mut Store, map: TermId) -> Option<Operand> {
        let map = self.whole(store, map)?;
        let now = self.now_term(store, map);
        matches!(store.view(now), View::Map(_)).then_some(map)
    }

    /// The key that a term stands for. An unknown word has to be looked at first, because the same
    /// steps go on with the same words anyway.
    pub(super) fn key(&mut self, store: &mut Store, key: TermId) -> Option<Operand> {
        let key = self.whole(store, key)?;
        let is_known = matches!(key, Operand::KnownTerm(_)) || self.integer(store, key).is_some();
        is_known.then_some(key)
    }

    /// Two maps put together, one of which has only known keys. None if they share one.
    pub(super) fn join_maps(&mut self, store: &mut Store, a: TermId, b: TermId) -> Option<TermId> {
        let (entries, map) = match (store.view(a), store.view(b)) {
            (View::Map(a), _) => (a, b),
            (_, View::Map(b)) => (b, a),
            _ => return None,
        };
        let mut whole = self.map(store, map)?;
        for (key, value) in store.entries(entries) {
            if self.lookup(store, map, key)?.is_some() {
                return None;
            }
            let (key, value) = (self.key(store, key)?, self.whole(store, value)?);
            whole = self.put(store, whole, key, value)?;
        }
        Some(self.form(store, whole))
    }

    /// What a map is a changed version of, and the key and maybe the value of the change.
    fn change(&self, map: Operand) -> Option<(Operand, Operand, Option<Operand>)> {
        match *self.origin(map)? {
            Origin::Put([map, key, value]) => Some((map, key, Some(value))),
            Origin::Taken([map, key]) => Some((map, key, None)),
            _ => None,
        }
    }

    /// Whether two keys are the same.
    fn is_same(&mut self, store: &mut Store, a: Operand, b: Operand) -> bool {
        let question = match (self.integer(store, a), self.integer(store, b)) {
            (Some(a), Some(b)) => Question::Equal(a, b),
            _ => Question::Same(a, b),
        };
        self.is_true(store, question)
    }

    /// The value of a key, if it has one.
    pub(super) fn lookup(
        &mut self,
        store: &mut Store,
        map: TermId,
        key: TermId,
    ) -> Option<Option<TermId>> {
        let (mut map, key) = (self.map(store, map)?, self.key(store, key)?);
        while let Some((before, changed, value)) = self.change(map) {
            if self.is_same(store, key, changed) {
                return Some(value.map(|value| self.form(store, value)));
            }
            map = before;
        }
        if !self.is_true(store, Question::Has(map, key)) {
            return Some(None);
        }
        let (whole, own) = (self.now_term(store, map), self.now_term(store, key));
        let whole = collection(store, whole);
        let value = store.get(whole, own).expect("the key is there");
        if let (Operand::KnownTerm(_), Operand::KnownTerm(_)) = (map, key) {
            return Some(Some(value));
        }
        let sort = self.sort_inside(whole.sort)?;
        let found = self.value(store, Origin::Got([map, key]));
        Some(Some(self.found(store, sort, found)))
    }

    /// A map with a new value for a key. There is at most one change for each key.
    pub(super) fn put(
        &mut self,
        store: &mut Store,
        map: Operand,
        key: Operand,
        value: Operand,
    ) -> Option<Operand> {
        let changed = match self.change(map) {
            Some((before, other, _)) if self.is_same(store, key, other) => {
                self.changed(store, before, key, Some(value))
            }
            Some((before, other, old)) => {
                let before = self.put(store, before, key, value)?;
                self.changed(store, before, other, old)
            }
            None => self.changed(store, map, key, Some(value)),
        };
        Some(changed)
    }

    /// A map without a key.
    pub(super) fn take(
        &mut self,
        store: &mut Store,
        map: Operand,
        key: Operand,
    ) -> Option<Operand> {
        let changed = match self.change(map) {
            Some((before, other, _)) if self.is_same(store, key, other) => {
                self.changed(store, before, key, None)
            }
            Some((before, other, old)) => {
                let before = self.take(store, before, key)?;
                self.changed(store, before, other, old)
            }
            None => self.changed(store, map, key, None),
        };
        Some(changed)
    }

    /// Writes down one change of a map.
    fn changed(
        &mut self,
        store: &mut Store,
        map: Operand,
        key: Operand,
        value: Option<Operand>,
    ) -> Operand {
        let origin = match value {
            Some(value) => Origin::Put([map, key, value]),
            None => Origin::Taken([map, key]),
        };
        Operand::Value(self.value(store, origin))
    }

    /// A map with some unknown entries, as changes of the empty one.
    pub(super) fn whole_map(&mut self, store: &mut Store, term: TermId) -> Option<Operand> {
        let map = collection(store, term);
        let mut whole = Operand::KnownTerm(store.empty_map(map.sort));
        for (key, value) in store.entries(map) {
            let (key, value) = (self.whole(store, key)?, self.whole(store, value)?);
            whole = self.changed(store, whole, key, Some(value));
        }
        Some(whole)
    }

    /// The sort of the values of a map, or of the items of a list.
    pub(super) fn sort_inside(&self, sort: SortId) -> Option<SortId> {
        match self.definition.sort(sort).kind {
            SortKind::Map(symbols) | SortKind::List(symbols) => {
                self.definition.symbol(symbols.element).args.last().copied()
            }
            _ => None,
        }
    }
}

/// A map, and the entries that aren't in it yet. The key of each is in the hole with this number.
type Kept = (Operand, Vec<(usize, Operand)>);

/// Values of a map that wait in registers.
impl Recording<'_> {
    /// Puts the entries of a stop, which aren't in their maps yet, into the configuration.
    pub(in crate::replay) fn remember(
        &mut self,
        store: &mut Store,
        configuration: TermId,
        stop: &Stopover,
    ) -> TermId {
        let places = stop.places();
        let value = |place| Operand::Value(u32::try_from(place).expect("the holes are limited"));
        for (hole, &place) in stop.holes.iter().zip(&places) {
            let Hole::Memory(entries) = hole else { continue };
            let mut map = value(place);
            let now = self.now_term(store, map);
            let sort = self.sort_of(store, now);
            for (entry, at) in entries.iter().zip(place + 1..) {
                let key = self.as_term(store, value(places[entry.key]));
                let own = self.waiting(store, sort, at, entry.is_integer);
                map = self.changed(store, map, key, Some(own));
            }
            if let (Operand::Value(old), Operand::Value(new)) = (value(place), map) {
                let form = Recording::term(store, sort, new, false);
                self.forms.insert(Operand::Value(old), form);
                self.forms.insert(map, form);
            }
        }
        let configuration = self.resolve(store, configuration);
        // Only the configuration has the new maps. The old ones are what the changes start from.
        for (hole, &place) in stop.holes.iter().zip(&places) {
            if let Hole::Memory(_) = hole {
                self.forms.remove(&value(place));
            }
        }
        configuration
    }

    /// A value that waits for its place in a map of this sort, as a term.
    fn waiting(
        &mut self,
        store: &mut Store,
        sort: SortId,
        place: usize,
        is_integer: bool,
    ) -> Operand {
        let value = u32::try_from(place).expect("the holes are limited");
        if is_integer {
            let whole = self.as_term(store, Operand::Value(value));
            // Whoever reads it can compute with it at once.
            let form = Recording::term(store, self.int, value, false);
            self.forms.insert(whole, form);
            return whole;
        }
        let inside = self.sort_inside(sort).expect("it is a map");
        self.unknown(store, inside, value);
        Operand::Value(value)
    }

    /// What is in the holes at the end of a recording. A value stays out of its map if another hole
    /// holds its key, because then the next recording finds it at once.
    pub(in crate::replay) fn keep_entries(
        &mut self,
        store: &mut Store,
        holes: &[Operand],
        kinds: &mut [Hole],
    ) -> Option<Vec<Operand>> {
        let integers = holes.iter().zip(&*kinds).zip(0..);
        let integers = integers.filter(|((_, kind), _)| **kind == Hole::Integer);
        let mut places = HashMap::new();
        for ((&hole, _), place) in integers {
            places.entry(hole).or_insert(place);
        }
        let mut words = Vec::new();
        for (&hole, kind) in holes.iter().zip(kinds) {
            let entries =
                if *kind == Hole::Term { self.entries(store, hole, &places)? } else { None };
            let Some((map, mut entries)) = entries else {
                words.push(hole);
                continue;
            };
            entries.sort_unstable_by_key(|entry| entry.0);
            words.push(map);
            let integers = entries.iter().map(|&(key, value)| {
                let integer = self.integer(store, value);
                words.push(integer.unwrap_or(value));
                Entry { key, is_integer: integer.is_some() }
            });
            *kind = Hole::Memory(integers.collect());
        }
        Some(words)
    }

    /// The entries of a map that can stay in registers, and the map with all other changes. `places`
    /// says which holes hold which integers.
    fn entries(
        &mut self,
        store: &mut Store,
        map: Operand,
        places: &HashMap<Operand, usize>,
    ) -> Option<Option<Kept>> {
        let (mut before, mut changes) = (map, Vec::new());
        while let Some((next, key, value)) = self.change(before) {
            changes.push((key, value));
            before = next;
        }
        let place = |own: &Self, store: &Store, key| {
            let key = own.integer(store, key)?;
            // The hole may hold it under another name.
            let found = own.equals(key).find_map(|other| places.get(&other));
            places.get(&key).or(found).copied()
        };
        let (mut kept, mut entries) = (before, Vec::new());
        let mut written = Vec::new();
        for (key, value) in changes.into_iter().rev() {
            written.push(key);
            match (place(self, store, key), value) {
                (Some(place), Some(value)) => entries.push((place, value)),
                _ => kept = self.changed(store, kept, key, value),
            }
        }
        // What was read is known as well, unless it was written to since.
        for value in 0..self.origins.len() {
            let Origin::Got([map, key]) = self.origins[value] else { continue };
            // Another recording may have read it, and not this one.
            let Some(value) = u32::try_from(value).ok().filter(|&it| self.is_needed(it)) else {
                continue;
            };
            let Some(place) = place(self, store, key).filter(|_| map == before) else { continue };
            if entries.iter().all(|&(other, _)| other != place)
                && !written.iter().any(|&other| self.is_same(store, key, other))
            {
                entries.push((place, Operand::Value(value)));
            }
        }
        Some((!entries.is_empty()).then_some((kept, entries)))
    }

    /// Everything that was found to be equal to an integer.
    fn equals(&self, integer: Operand) -> impl Iterator<Item = Operand> {
        self.checks.iter().filter_map(move |check| match check.question {
            Question::Equal(a, b) if check.answer && a == integer => Some(b),
            Question::Equal(a, b) if check.answer && b == integer => Some(a),
            _ => None,
        })
    }

    /// An integer as a term.
    fn as_term(&mut self, store: &mut Store, integer: Operand) -> Operand {
        Operand::Value(self.value(store, Origin::Term([integer])))
    }
}
