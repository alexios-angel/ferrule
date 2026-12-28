//! Maps and lists in a recording.
//!
//! A program's memory is a map, and its calls are a list. Both change all the time, so a recording
//! doesn't know what is in them. It writes down what is read and changed. Something that is written
//! and then read again needs no look into the map, as long as it is known which keys are the same.

use super::record::{Now, Operand, Operation, Origin, Question, Recording};
use super::{Entry, Hole, Stopover};
use ferrule_kore::SortKind;
use ferrule_term::{Collection, Int, SortId, Store, TermId, View};
use hashbrown::HashMap;

/// A list as far as it is known: items, maybe a list that isn't known, and more items. If there is no
/// such list, all items are in `front`.
#[derive(Default)]
struct Pieces {
    front: Vec<Operand>,
    middle: Option<Operand>,
    back: Vec<Operand>,
}

/// Computes an operation on a map or a list that isn't known. None if it can't be recorded.
pub(super) fn operate(
    recording: &mut Recording,
    store: &mut Store,
    hook: &str,
    args: &[TermId],
) -> Option<TermId> {
    match (hook, args) {
        ("MAP.in_keys", &[key, map]) => {
            let found = recording.lookup(store, map, key)?.is_some();
            Some(TermId::from_bool(found))
        }
        ("MAP.lookup", &[map, key]) => recording.lookup(store, map, key)?,
        ("MAP.update", &[map, key, value]) => {
            let (map, key) = (recording.map(store, map)?, recording.key(store, key)?);
            let value = recording.whole(store, value)?;
            let changed = recording.put(store, map, key, value)?;
            Some(recording.form(store, changed))
        }
        ("MAP.remove", &[map, key]) => {
            let (map, key) = (recording.map(store, map)?, recording.key(store, key)?);
            let changed = recording.take(store, map, key)?;
            Some(recording.form(store, changed))
        }
        ("MAP.concat", &[a, b]) => recording.join_maps(store, a, b),
        ("MAP.size" | "LIST.size", &[of]) => {
            let of = recording.whole(store, of)?;
            recording.size(store, of)
        }
        ("LIST.get", &[list, place]) => {
            let View::Int(Int::Small(place)) = store.view(place) else { return None };
            recording.item(store, list, place)
        }
        ("LIST.range", &[list, front, back]) => {
            let end = |end| match store.view(end) {
                View::Int(Int::Small(end)) => usize::try_from(end).ok(),
                _ => None,
            };
            let (front, back) = (end(front)?, end(back)?);
            recording.range(store, list, front, back)
        }
        ("LIST.concat", &[a, b]) => recording.concat(store, a, b),
        _ => None,
    }
}

pub(super) fn collection(store: &Store, map: TermId) -> Collection {
    match store.view(map) {
        View::Map(map) => map,
        _ => unreachable!("only maps are recorded as maps"),
    }
}

fn items(store: &Store, list: TermId) -> &[TermId] {
    match store.view(list) {
        View::List { items, .. } => items,
        _ => unreachable!("only lists are recorded as lists"),
    }
}

/// How many entries or items something has.
pub(super) fn size(store: &Store, of: TermId) -> i64 {
    let size = match store.view(of) {
        View::Map(map) => map.size as usize,
        _ => items(store, of).len(),
    };
    i64::try_from(size).expect("it fits into memory")
}

/// An item of a list, counted from the end if the number is negative.
pub(super) fn item(store: &Store, list: TermId, place: i32) -> TermId {
    let items = items(store, list);
    let at = place.unsigned_abs() as usize;
    items[if place < 0 { items.len() - at } else { at }]
}

/// A list without so many items at each end.
pub(super) fn range(store: &mut Store, list: TermId, front: u32, back: u32) -> TermId {
    let View::List { sort, items } = store.view(list) else {
        unreachable!("only lists are recorded as lists")
    };
    let left = items[front as usize..items.len() - back as usize].to_vec();
    store.list(sort, &left)
}

/// Items put together. The part at `middle`, counted from one, is a list itself; 0 if none is.
pub(super) fn join(store: &mut Store, sort: SortId, parts: &[TermId], middle: usize) -> TermId {
    let mut all = Vec::with_capacity(parts.len());
    for (place, &part) in (1..).zip(parts) {
        match place == middle {
            true => all.extend_from_slice(items(store, part)),
            false => all.push(part),
        }
    }
    store.list(sort, &all)
}

/// Computes a value that comes from a map or a list.
pub(super) fn evaluate(store: &mut Store, origin: &Origin, parts: &[TermId]) -> Now {
    Now::Term(match *origin {
        Origin::Got(_) => {
            store.get(collection(store, parts[0]), parts[1]).expect("the key was found")
        }
        Origin::Put(_) => store.insert_entry(collection(store, parts[0]), parts[1], parts[2]),
        Origin::Taken(_) => store.remove_entry(collection(store, parts[0]), parts[1]),
        Origin::Size(_) => return Now::Integer(size(store, parts[0])),
        Origin::Item(_, place) => item(store, parts[0], place),
        Origin::Range(_, front, back) => range(store, parts[0], front, back),
        Origin::Joined { sort, middle, .. } => join(store, sort, parts, middle.unwrap_or(0)),
        _ => unreachable!("it has nothing to do with maps and lists"),
    })
}

/// Maps.
impl Recording<'_> {
    /// The map that a term stands for. None if it is something else.
    fn map(&mut self, store: &mut Store, map: TermId) -> Option<Operand> {
        let map = self.whole(store, map)?;
        let now = self.now_term(store, map);
        matches!(store.view(now), View::Map(_)).then_some(map)
    }

    /// The key that a term stands for. An unknown word has to be looked at first, because the same
    /// steps go on with the same words anyway.
    fn key(&mut self, store: &mut Store, key: TermId) -> Option<Operand> {
        let key = self.whole(store, key)?;
        let is_known = matches!(key, Operand::KnownTerm(_)) || self.integer(store, key).is_some();
        is_known.then_some(key)
    }

    /// Two maps put together, one of which has only known keys. None if they share one.
    fn join_maps(&mut self, store: &mut Store, a: TermId, b: TermId) -> Option<TermId> {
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
    fn lookup(&mut self, store: &mut Store, map: TermId, key: TermId) -> Option<Option<TermId>> {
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
    fn put(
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
    fn take(&mut self, store: &mut Store, map: Operand, key: Operand) -> Option<Operand> {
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
    fn sort_inside(&self, sort: SortId) -> Option<SortId> {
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
    pub(super) fn remember(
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
    pub(super) fn keep_entries(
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

/// Lists.
impl Recording<'_> {
    fn pieces(&mut self, store: &mut Store, list: TermId) -> Option<Pieces> {
        let list = self.whole(store, list)?;
        let now = self.now_term(store, list);
        let View::List { items, .. } = store.view(now) else { return None };
        Some(match self.origin(list) {
            Some(Origin::Joined { parts, middle, .. }) => {
                let mut front = parts.clone();
                let back = middle.map_or(Vec::new(), |at| front.split_off(at));
                let middle = middle.is_some().then(|| front.pop().expect("it is the last one"));
                match middle {
                    // The list itself comes right before the items behind it.
                    Some(middle) => Pieces { front, middle: Some(middle), back },
                    None => Pieces { front, middle: None, back },
                }
            }
            None if items.is_empty() => Pieces::default(),
            _ => Pieces { middle: Some(list), ..Pieces::default() },
        })
    }

    /// The same, with at least so many items at both ends. A list in the middle that has too few of
    /// them is taken apart.
    fn with_ends(
        &mut self,
        store: &mut Store,
        list: TermId,
        front: usize,
        back: usize,
    ) -> Option<Pieces> {
        let pieces = self.pieces(store, list)?;
        let missing =
            front.saturating_sub(pieces.front.len()) + back.saturating_sub(pieces.back.len());
        let Some(middle) = pieces.middle.filter(|_| missing > 0) else { return Some(pieces) };
        let size = self.own_size(store, middle)?;
        let missing = Operand::Known(i64::try_from(missing).ok()?);
        let is_short = self.is_true(store, Question::Less(size, missing));
        if is_short { self.take_apart(store, pieces) } else { Some(pieces) }
    }

    /// Takes the list in the middle apart, so that all items are in front.
    fn take_apart(&mut self, store: &mut Store, mut pieces: Pieces) -> Option<Pieces> {
        let Some(list) = pieces.middle.take() else { return Some(pieces) };
        let whole = self.now_term(store, list);
        let own = items(store, whole).to_vec();
        let size = self.own_size(store, list)?;
        self.is_true(store, Question::Equal(size, Operand::Known(i64::try_from(own.len()).ok()?)));
        for (item, place) in own.into_iter().zip(0..) {
            pieces.front.push(match list {
                Operand::KnownTerm(_) => Operand::KnownTerm(item),
                _ => Operand::Value(self.value(store, Origin::Item([list], place))),
            });
        }
        pieces.front.append(&mut pieces.back);
        Some(pieces)
    }

    fn join(&mut self, store: &mut Store, sort: SortId, pieces: Pieces) -> Operand {
        let Pieces { front: mut parts, middle, back } = pieces;
        if let (Some(middle), true, true) = (middle, parts.is_empty(), back.is_empty()) {
            return middle;
        }
        parts.extend(middle);
        let middle = middle.map(|_| parts.len());
        parts.extend(back);
        Operand::Value(self.value(store, Origin::Joined { sort, parts, middle }))
    }

    /// A list with some unknown items.
    pub(super) fn whole_list(&mut self, store: &mut Store, term: TermId) -> Option<Operand> {
        let View::List { sort, items } = store.view(term) else { return None };
        let items = items.to_vec();
        let front = items.into_iter().map(|item| self.whole(store, item));
        let front = front.collect::<Option<Vec<Operand>>>()?;
        Some(self.join(store, sort, Pieces { front, ..Pieces::default() }))
    }

    /// How many entries or items there are.
    fn size(&mut self, store: &mut Store, of: Operand) -> Option<TermId> {
        let (rest, more) = match self.origin(of) {
            Some(Origin::Joined { parts, middle: Some(at), .. }) => {
                (parts[at - 1], parts.len() - 1)
            }
            Some(Origin::Joined { parts, middle: None, .. }) => {
                return Some(store.small_int(i64::try_from(parts.len()).ok()?));
            }
            _ => (of, 0),
        };
        let size = self.own_size(store, rest)?;
        let more = i64::try_from(more).ok()?;
        let value = match size {
            Operand::Value(value) => value,
            Operand::Known(size) => return Some(store.small_int(size + more)),
            Operand::KnownTerm(_) => unreachable!("a size is an integer"),
        };
        let sum = Origin::Computed(Operation::Add, [size, Operand::Known(more)]);
        let value = if more == 0 { value } else { self.value(store, sum) };
        Some(self.unknown(store, self.int, value))
    }

    /// The same, without looking at what it was made of.
    fn own_size(&mut self, store: &mut Store, of: Operand) -> Option<Operand> {
        let now = self.now_term(store, of);
        let size = match store.view(now) {
            View::Map(map) => i64::from(map.size),
            View::List { items, .. } => i64::try_from(items.len()).ok()?,
            _ => return None,
        };
        Some(match of {
            Operand::KnownTerm(_) => Operand::Known(size),
            _ => Operand::Value(self.value(store, Origin::Size([of]))),
        })
    }

    /// An item of a list, counted from the end if `place` is negative.
    fn item(&mut self, store: &mut Store, list: TermId, place: i64) -> Option<TermId> {
        let from_end = place < 0;
        let at = usize::try_from(if from_end { -1 - place } else { place }).ok()?;
        let ends = if from_end { (0, at + 1) } else { (at + 1, 0) };
        let Pieces { front, middle, back } = self.with_ends(store, list, ends.0, ends.1)?;
        let own = if from_end && middle.is_some() { back } else { front };
        if let Some(&own) = if from_end { own.iter().rev().nth(at) } else { own.get(at) } {
            return Some(self.form(store, own));
        }
        let (list, at) = (middle?, at - own.len());
        let whole = self.now_term(store, list);
        let View::List { sort, items } = store.view(whole) else { return None };
        let item = items[if from_end { items.len() - 1 - at } else { at }];
        if let Operand::KnownTerm(_) = list {
            return Some(item);
        }
        let place = i32::try_from(at).ok()?;
        let origin = Origin::Item([list], if from_end { -1 - place } else { place });
        let (sort, item) = (self.sort_inside(sort)?, self.value(store, origin));
        Some(self.found(store, sort, item))
    }

    /// The term for something that was in a map or a list. The rule that has found it looks at it at
    /// once, so its form has to be known.
    pub(super) fn found(&mut self, store: &mut Store, sort: SortId, number: u32) -> TermId {
        let value = Operand::Value(number);
        if !self.forms.contains_key(&value) {
            let form = self.look_inside(store, value);
            let form = form.unwrap_or_else(|| self.unread(store, sort, number));
            self.forms.insert(value, form);
        }
        self.form(store, value)
    }

    /// A list without so many items at each end.
    fn range(
        &mut self,
        store: &mut Store,
        list: TermId,
        front: usize,
        back: usize,
    ) -> Option<TermId> {
        let sort = self.sort_of(store, list);
        let mut pieces = self.with_ends(store, list, front, back)?;
        if let Some(middle) = pieces.middle {
            let ends =
                (front.saturating_sub(pieces.front.len()), back.saturating_sub(pieces.back.len()));
            pieces.front.drain(..front.min(pieces.front.len()));
            pieces.back.truncate(pieces.back.len().saturating_sub(back));
            pieces.middle = Some(self.shorter(store, sort, middle, ends)?);
        } else {
            let end = pieces.front.len().checked_sub(back)?;
            pieces.front = pieces.front.get(front..end)?.to_vec();
        }
        let rest = self.join(store, sort, pieces);
        Some(self.form(store, rest))
    }

    /// A list that isn't known, but has at least as many items as it loses at each end.
    fn shorter(
        &mut self,
        store: &mut Store,
        sort: SortId,
        list: Operand,
        (front, back): (usize, usize),
    ) -> Option<Operand> {
        if (front, back) == (0, 0) {
            return Some(list);
        }
        if let Operand::KnownTerm(known) = list {
            let left = items(store, known);
            let left = left[front..left.len() - back].to_vec();
            return Some(Operand::KnownTerm(store.list(sort, &left)));
        }
        let origin = Origin::Range([list], u32::try_from(front).ok()?, u32::try_from(back).ok()?);
        Some(Operand::Value(self.value(store, origin)))
    }

    /// Two lists put together. None if there is something unknown between known items.
    fn concat(&mut self, store: &mut Store, a: TermId, b: TermId) -> Option<TermId> {
        let sort = self.sort_of(store, a);
        let (mut a, mut b) = (self.pieces(store, a)?, self.pieces(store, b)?);
        // Between two lists that aren't known, there can be no others.
        match (a.middle, b.middle) {
            (Some(Operand::KnownTerm(_)), Some(_)) => a = self.take_apart(store, a)?,
            (Some(_), Some(Operand::KnownTerm(_))) => b = self.take_apart(store, b)?,
            _ => {}
        }
        let pieces = match (a.middle, b.middle) {
            (_, None) => {
                a.back.append(&mut b.front);
                a.back.append(&mut b.back);
                a
            }
            (None, _) => {
                a.front.append(&mut a.back);
                a.front.append(&mut b.front);
                Pieces { front: a.front, ..b }
            }
            _ => return None,
        };
        let list = self.join(store, sort, pieces);
        Some(self.form(store, list))
    }
}
