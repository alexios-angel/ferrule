//! Terms that replayed rounds make, and that few need for long.
//!
//! The store has every term only once. So whoever makes one has to hash it and look for it there, and
//! a map gets new parts from its top down with every change. Most of these terms are thrown away
//! in the next round. That's why they are young at first: they stay here as they were made. A term
//! grows up, and so gets into the store, if it is still in use when the code ends, or if somebody
//! has to know whether it is the same as another one.

use super::collections::{collection, size};
use super::words::{Meaning, Word, from_meaning, meaning, to_word};
use ferrule_term::{Collection, SortId, Store, SymbolId, TermId, View};
use hashbrown::HashMap;

mod grow;
mod lists;

/// About how many bytes a value takes besides its parts, and an entry that was looked at.
const VALUE: usize = size_of::<Value>();
const SLOT: usize = 2 * size_of::<(Word, Slot)>();

/// The word for no term at all. It is what a map has for a key that isn't there.
const NOTHING: Word = -4;

#[derive(Clone, Copy)]
struct Value {
    kind: Kind,
    /// Where its parts start and end.
    parts: (u32, u32),
}

#[derive(Clone, Copy)]
enum Kind {
    App(SymbolId),
    List(List),
}

#[derive(Clone, Copy)]
struct List {
    sort: SortId,
    size: u32,
    /// So many of its parts come before the `middle`.
    front: u32,
    /// If there is a middle, the part after the front ones is a list itself, and all of its items
    /// belong to this one, without so many at each end. Only a list in the store can be cut.
    middle: Option<[u32; 2]>,
}

/// A large map that changes. Every change makes another map, and all of them can still be asked for.
/// But only the last one is quick.
struct Changing {
    /// The map in the store that it was at first.
    base: Collection,
    size: u32,
    /// The entries that somebody has looked at or changed.
    slots: HashMap<Word, Slot>,
    /// The keys that got another value, and what they had before.
    log: Vec<(Word, Word)>,
}

struct Slot {
    old: Word,
    now: Word,
}

/// The young terms.
#[derive(Default)]
pub(super) struct Young {
    values: Vec<Value>,
    parts: Vec<Word>,
    maps: Vec<Changing>,
    /// Those that have grown up.
    grown: HashMap<Word, TermId>,
    /// About how many bytes all of this takes, without the maps that have stayed here.
    pub(super) bytes: usize,
    /// The same for those maps.
    pub(super) kept: usize,
}

/// The value of a key in a map in the store.
fn old_value(store: &Store, map: Collection, key: Word) -> Word {
    let key = match meaning(key) {
        Meaning::Old(key) => Some(key),
        // A map can't have a key that isn't in the store.
        Meaning::Integer(key) => store.find_small_int(key),
        _ => unreachable!("a key has grown up"),
    };
    let value = key.and_then(|key| store.get(map, key));
    value.map_or(NOTHING, |value| to_word(store, value))
}

impl Changing {
    fn slot(&mut self, store: &Store, key: Word, bytes: &mut usize) -> &mut Slot {
        let base = self.base;
        self.slots.entry(key).or_insert_with(|| {
            *bytes += SLOT;
            let old = old_value(store, base, key);
            Slot { old, now: old }
        })
    }

    /// The keys with other values than at first, after the first `changes` ones.
    fn after(&self, changes: u32) -> Vec<(Word, Word)> {
        let later = self.log[changes as usize..].iter().rev().copied();
        let undone: HashMap<Word, Word> = later.collect();
        let entries = self.slots.iter().map(|(key, slot)| {
            let now = undone.get(key).unwrap_or(&slot.now);
            (*key, slot.old, *now)
        });
        let changed = entries.filter(|&(_, old, now)| old != now);
        changed.map(|(key, _, now)| (key, now)).collect()
    }
}

/// Making terms and looking at them.
impl Young {
    /// Lets the terms that these words stand for grow up, and forgets all others. If `is_last` is
    /// false, a map that has changed stays here, because its next change is likely to follow.
    pub(super) fn settle(&mut self, store: &mut Store, words: &mut [Word], is_last: bool) {
        let mut maps = Vec::new();
        for word in &mut *words {
            match self.latest(*word) {
                Some(map) if !is_last => maps.push(map),
                _ => {
                    let term = self.grow(store, *word);
                    *word = to_word(store, term);
                }
            }
        }
        maps.sort_unstable();
        maps.dedup();
        for &map in &maps {
            self.grow_values(store, map);
        }
        self.forget_all_but(&maps, words);
    }

    /// Lets the values that a map has got since the last time grow up.
    fn grow_values(&mut self, store: &mut Store, map: usize) {
        let keys: Vec<Word> = self.maps[map].log.iter().map(|&(key, _)| key).collect();
        for key in keys {
            let value = self.maps[map].slots[&key].now;
            if value != NOTHING {
                let term = self.grow(store, value);
                let slot = self.maps[map].slots.get_mut(&key).expect("it was just there");
                slot.now = to_word(store, term);
            }
        }
    }

    /// Forgets all but the last states of some maps, and gives those new numbers in the words.
    fn forget_all_but(&mut self, maps: &[usize], words: &mut [Word]) {
        let mut numbers = 0..;
        let stays = |number| maps.binary_search(&number).is_ok();
        self.maps.retain(|_| numbers.next().is_some_and(stays));
        self.maps.iter_mut().for_each(|map| map.log.clear());
        for word in words {
            if let Meaning::Changed(map, _) = meaning(*word) {
                let number = maps.binary_search(&(map as usize)).expect("it stays");
                *word = from_meaning(Meaning::Changed(number as u32, 0));
            }
        }
        self.values.clear();
        self.parts.clear();
        self.grown.clear();
        self.bytes = 0;
        self.kept = self.maps.iter().map(|map| map.slots.len() * SLOT).sum();
    }

    fn add(&mut self, kind: Kind, parts: impl IntoIterator<Item = Word>) -> Word {
        let start = self.parts.len();
        self.parts.extend(parts);
        let end = self.parts.len();
        self.bytes += VALUE + (end - start) * size_of::<Word>();
        // There is no room for more than that.
        self.values.push(Value { kind, parts: (start as u32, end as u32) });
        from_meaning(Meaning::Young(self.values.len() as u32 - 1))
    }

    /// A symbol applied to arguments.
    pub(super) fn app(&mut self, symbol: SymbolId, args: impl IntoIterator<Item = Word>) -> Word {
        self.add(Kind::App(symbol), args)
    }

    fn parts(&self, value: Value) -> &[Word] {
        &self.parts[value.parts.0 as usize..value.parts.1 as usize]
    }

    /// The symbol that is applied to something in this term.
    pub(super) fn symbol(&self, store: &Store, term: Word) -> Option<SymbolId> {
        match meaning(term) {
            Meaning::Young(at) => match self.values[at as usize].kind {
                Kind::App(symbol) => Some(symbol),
                Kind::List(_) => None,
            },
            Meaning::Old(term) => match store.view(term) {
                View::App { symbol, .. } => Some(symbol),
                _ => None,
            },
            _ => None,
        }
    }

    /// An argument of a term, which has one there.
    pub(super) fn argument(&self, store: &Store, term: Word, place: u32) -> Word {
        match meaning(term) {
            Meaning::Young(at) => self.parts(self.values[at as usize])[place as usize],
            Meaning::Old(term) => match store.view(term) {
                View::App { args, .. } => to_word(store, args[place as usize]),
                _ => unreachable!("its symbol was checked"),
            },
            _ => unreachable!("its symbol was checked"),
        }
    }

    /// Whether two terms are the same.
    pub(super) fn is_same(&mut self, store: &mut Store, a: Word, b: Word) -> bool {
        let is_old = |word| matches!(meaning(word), Meaning::Old(_) | Meaning::Integer(_));
        if a == b || (is_old(a) && is_old(b)) {
            return a == b;
        }
        self.symbol(store, a) == self.symbol(store, b) && self.grow(store, a) == self.grow(store, b)
    }

    /// How many entries or items something has.
    pub(super) fn size(&mut self, store: &mut Store, of: Word) -> i64 {
        match meaning(of) {
            Meaning::Young(at) => match self.values[at as usize].kind {
                Kind::List(list) => list.size.into(),
                Kind::App(_) => unreachable!("only lists and maps have a size"),
            },
            _ => match self.latest(of) {
                Some(map) => self.maps[map].size.into(),
                None => {
                    let of = self.grow(store, of);
                    size(store, of)
                }
            },
        }
    }
}

/// Maps.
impl Young {
    /// The number of a map that changes, if this is the last one that it has become.
    fn latest(&self, map: Word) -> Option<usize> {
        match meaning(map) {
            Meaning::Changed(map, changes) => {
                let map = map as usize;
                (self.maps[map].log.len() == changes as usize).then_some(map)
            }
            _ => None,
        }
    }

    /// A key as a word that no other word is the same as.
    fn key(&mut self, store: &mut Store, key: Word) -> Word {
        match meaning(key) {
            Meaning::Old(_) | Meaning::Integer(_) => key,
            _ => {
                let key = self.grow(store, key);
                to_word(store, key)
            }
        }
    }

    /// The value of a key in a map.
    pub(super) fn get(&mut self, store: &mut Store, map: Word, key: Word) -> Option<Word> {
        let key = self.key(store, key);
        let value = match self.latest(map) {
            Some(map) => self.maps[map].slot(store, key, &mut self.bytes).now,
            None => {
                let map = self.grow(store, map);
                old_value(store, collection(store, map), key)
            }
        };
        (value != NOTHING).then_some(value)
    }

    /// The map with another value for a key.
    pub(super) fn put(&mut self, store: &mut Store, map: Word, key: Word, value: Word) -> Word {
        let key = self.key(store, key);
        let at = match self.latest(map) {
            Some(at) => at,
            None => {
                let map = self.grow(store, map);
                let base = collection(store, map);
                let (slots, log) = (HashMap::new(), Vec::new());
                self.maps.push(Changing { base, size: base.size, slots, log });
                self.maps.len() - 1
            }
        };
        let map = &mut self.maps[at];
        let slot = map.slot(store, key, &mut self.bytes);
        let before = std::mem::replace(&mut slot.now, value);
        if before != value {
            map.log.push((key, before));
            map.size = map.size + u32::from(before == NOTHING) - u32::from(value == NOTHING);
            self.bytes += size_of::<(Word, Word)>();
        }
        from_meaning(Meaning::Changed(at as u32, map.log.len() as u32))
    }

    /// The map without a key.
    pub(super) fn remove(&mut self, store: &mut Store, map: Word, key: Word) -> Word {
        self.put(store, map, key, NOTHING)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::collections::{item, join, range};
    use crate::replay::words::to_integer;
    use ferrule_term::Int;
    use proptest::prelude::*;

    /// Words, and the terms that they stand for.
    #[derive(Default)]
    struct Both {
        store: Store,
        young: Young,
        /// Lists, maps, and all others.
        known: [Vec<(Word, TermId)>; 3],
    }

    const LIST: usize = 0;
    const MAP: usize = 1;
    const OTHER: usize = 2;
    const SYMBOL: SymbolId = SymbolId(1);

    impl Both {
        fn new() -> Both {
            let mut both = Both::default();
            let store = &mut both.store;
            let mut terms: Vec<TermId> =
                [0, 1, 2, i64::MAX, i64::MIN].map(|value| store.small_int(value)).to_vec();
            terms.extend([store.int(&(num_bigint::BigInt::from(1) << 80)), store.string("text")]);
            terms.extend([store.empty_map(SortId(1)), store.list(SortId(2), &[])]);
            terms.push(store.list(SortId(2), &terms.clone()));
            for term in terms {
                both.add(to_word(&both.store, term), term);
            }
            both
        }

        fn add(&mut self, word: Word, term: TermId) {
            let kind = match self.store.view(term) {
                View::List { .. } => LIST,
                View::Map(_) => MAP,
                _ => OTHER,
            };
            self.known[kind].push((word, term));
        }

        fn pick(&self, kind: usize, at: usize) -> (Word, TermId) {
            self.known[kind][at % self.known[kind].len()]
        }

        fn any(&self, at: usize) -> (Word, TermId) {
            self.pick(at % 3, at / 3)
        }

        /// Does something with words, and the same with their terms.
        fn step(&mut self, what: usize, [a, b, c]: [usize; 3]) {
            let (list, map) = (self.pick(LIST, a), self.pick(MAP, a));
            let (one, two) = (self.any(b), self.any(c));
            let Both { store, young, .. } = self;
            let (word, term) = match what {
                0 => (young.app(SYMBOL, [one.0, two.0]), store.app(SYMBOL, &[one.1, two.1])),
                1 => {
                    let parts = [one, list, two];
                    let choices = [(&parts[..1], 0), (&parts[..2], 2), (&parts[1..], 1)];
                    let (parts, middle) = choices.get(c % 4).copied().unwrap_or((&parts, 2));
                    let terms: Vec<TermId> = parts.iter().map(|part| part.1).collect();
                    let words = parts.iter().map(|part| part.0);
                    let word = young.join(store, SortId(2), words, middle);
                    (word, join(store, SortId(2), &terms, middle as usize))
                }
                2 => {
                    let front = b as u32 % (size(store, list.1) as u32 + 1);
                    let back = c as u32 % (size(store, list.1) as u32 - front + 1);
                    (young.range(store, list.0, [front, back]), range(store, list.1, front, back))
                }
                3 if size(store, list.1) > 0 => {
                    let place = b as i32 % size(store, list.1) as i32;
                    let place = if c % 2 == 0 { place } else { -1 - place };
                    (young.item(store, list.0, place), item(store, list.1, place))
                }
                4 => {
                    let old = collection(store, map.1);
                    let word = young.put(store, map.0, one.0, two.0);
                    (word, store.insert_entry(old, one.1, two.1))
                }
                5 => {
                    let old = collection(store, map.1);
                    (young.remove(store, map.0, one.0), store.remove_entry(old, one.1))
                }
                6 => {
                    let value = young.get(store, map.0, one.0);
                    let expected = store.get(collection(store, map.1), one.1);
                    assert_eq!(value.is_some(), expected.is_some());
                    let Some(both) = value.zip(expected) else { return };
                    both
                }
                _ => return self.ask(one, two),
            };
            self.add(word, term);
        }

        /// Asks what can be asked about a term, and whether it is the same as another one.
        fn ask(&mut self, one: (Word, TermId), two: (Word, TermId)) {
            let Both { store, young, .. } = self;
            assert_eq!(young.is_same(store, one.0, two.0), one.1 == two.1);
            let symbol = young.symbol(store, one.0);
            match store.view(one.1) {
                View::App { symbol: expected, args } => {
                    assert_eq!(symbol, Some(expected));
                    let (word, term) = (young.argument(store, one.0, 1), args[1]);
                    self.add(word, term);
                }
                View::List { .. } | View::Map(_) => {
                    assert_eq!(young.size(store, one.0), size(store, one.1));
                }
                View::Int(Int::Small(value)) => assert_eq!(to_integer(store, one.0), Some(value)),
                _ => assert_eq!((symbol, to_integer(store, one.0)), (None, None)),
            }
        }

        /// Lets all of them grow up, but maps that change only if `is_last` is true. Then all have to
        /// be the terms that they stand for.
        fn settle(&mut self, is_last: bool) {
            let mut words: Vec<Word> = self.known.iter().flatten().map(|both| both.0).collect();
            self.young.settle(&mut self.store, &mut words, is_last);
            for ((word, term), settled) in self.known.iter_mut().flatten().zip(words) {
                assert!(!is_last || settled == to_word(&self.store, *term));
                *word = settled;
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        /// Whatever is done with young terms gives the same as with terms in the store.
        #[test]
        fn young_terms_are_like_those_in_the_store(
            steps in prop::collection::vec((0usize..8, prop::array::uniform3(0usize..1000)), 0..200),
            rounds in 1usize..100,
        ) {
            let mut both = Both::new();
            for (round, number) in steps.chunks(rounds).zip(1..) {
                round.iter().for_each(|&(what, with)| both.step(what, with));
                both.settle(number % 4 == 0);
            }
            both.settle(true);
        }
    }
}
