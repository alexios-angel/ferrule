//! Sets and maps.
//!
//! Both are trees whose shape depends only on what is in them. So equal maps are the same term
//! however they were built, and an update adds a few nodes instead of copying the map.
//!
//! The hash of a key says where it goes: four bits for each level, which choose one of 16 places.
//! A place holds one entry, or a tree if several keys go there. To keep the shape fixed, a tree
//! below the top never holds just one entry. A set is a map from each item to itself.

use crate::content::{Collection, Content};
use crate::{SortId, Store, TermId, View};

/// The bits of a hash that one level uses.
const BITS: u32 = 4;
/// The levels that the 63 bits of a hash are enough for. Below them, equal hashes share a bucket.
const LEVELS: u32 = 16;

/// A key and its value.
type Entry = (TermId, TermId);

/// What is left of a tree after an entry was taken out.
enum Rest {
    /// The key wasn't there.
    Unchanged,
    Empty,
    /// A single entry, which moves up into the tree above.
    One(Entry),
    Tree(TermId),
}

/// Where a key sits in a branch, as one bit of its two masks.
fn place(hash: u64, level: u32) -> u16 {
    1 << ((hash >> (level * BITS)) & 15)
}

/// How many bits of `mask` come before `bit`.
fn before(mask: u16, bit: u16) -> usize {
    (mask & (bit - 1)).count_ones() as usize
}

impl Store {
    /// A set without items.
    pub fn empty_set(&mut self, sort: SortId) -> TermId {
        self.add(Content::Term(View::Set(Collection { sort, size: 0, root: TermId(0) })))
    }

    /// A map without entries.
    pub fn empty_map(&mut self, sort: SortId) -> TermId {
        self.add(Content::Term(View::Map(Collection { sort, size: 0, root: TermId(0) })))
    }

    /// Whether the set has this item.
    pub fn contains(&self, set: Collection, item: TermId) -> bool {
        self.get(set, item).is_some()
    }

    /// The value of this key.
    pub fn get(&self, map: Collection, key: TermId) -> Option<TermId> {
        let hash = self.hash(key);
        let mut node = (map.size > 0).then_some(map.root)?;
        let mut level = 0;
        while let Content::Branch { entries, branches, items } = self.content(node) {
            let bit = place(hash, level);
            if entries & bit != 0 {
                let at = 2 * before(entries, bit);
                return (items[at] == key).then_some(items[at + 1]);
            }
            if branches & bit == 0 {
                return None;
            }
            node = items[2 * entries.count_ones() as usize + before(branches, bit)];
            level += 1;
        }
        let Content::Bucket { items } = self.content(node) else {
            unreachable!("a tree consists of branches and buckets")
        };
        pairs(items).find(|entry| entry.0 == key).map(|entry| entry.1)
    }

    /// Some key of a map, or some item of a set, unless it is empty.
    pub fn first_key(&self, map: Collection) -> Option<TermId> {
        let mut node = (map.size > 0).then_some(map.root)?;
        while let Content::Branch { entries: 0, items, .. } = self.content(node) {
            node = items[0];
        }
        self.content(node).children().first().copied()
    }

    /// Whether there is an unknown anywhere inside a key of a map, or an item of a set.
    pub fn has_unknown_keys(&self, map: Collection) -> bool {
        // Most collections have no unknown at all, and that takes no search.
        map.size > 0
            && self.has_unknowns(map.root)
            && self.entries(map).iter().any(|&(key, _)| self.has_unknowns(key))
    }

    /// The set with this item added.
    pub fn insert_item(&mut self, set: Collection, item: TermId) -> TermId {
        let set = self.insert(set, item, item);
        self.add(Content::Term(View::Set(set)))
    }

    /// The set without this item.
    pub fn remove_item(&mut self, set: Collection, item: TermId) -> TermId {
        let set = self.remove(set, item);
        self.add(Content::Term(View::Set(set)))
    }

    /// The map in which this key has this value.
    pub fn insert_entry(&mut self, map: Collection, key: TermId, value: TermId) -> TermId {
        let map = self.insert(map, key, value);
        self.add(Content::Term(View::Map(map)))
    }

    /// The map without this key.
    pub fn remove_entry(&mut self, map: Collection, key: TermId) -> TermId {
        let map = self.remove(map, key);
        self.add(Content::Term(View::Map(map)))
    }

    /// Everything that is in either of two sets.
    pub fn union(&mut self, a: Collection, b: Collection) -> TermId {
        let (small, large) = if a.size < b.size { (a, b) } else { (b, a) };
        let items = self.items(small);
        let set = items.into_iter().fold(large, |set, item| self.insert(set, item, item));
        self.add(Content::Term(View::Set(set)))
    }

    /// A map with the entries of another one added, which win where both have a key.
    pub fn update(&mut self, map: Collection, with: Collection) -> TermId {
        let entries = self.entries(with);
        let map = entries.into_iter().fold(map, |map, (key, value)| self.insert(map, key, value));
        self.add(Content::Term(View::Map(map)))
    }

    /// Two maps put together, or nothing if they share a key.
    pub fn join(&mut self, a: Collection, b: Collection) -> Option<TermId> {
        let (small, large) = if a.size < b.size { (a, b) } else { (b, a) };
        let shared = self.entries(small).iter().any(|&(key, _)| self.get(large, key).is_some());
        (!shared).then(|| self.update(large, small))
    }

    /// The entries of a map, in an order that depends on the keys only.
    pub fn entries(&self, map: Collection) -> Vec<(TermId, TermId)> {
        let mut found = Vec::with_capacity(map.size as usize);
        if map.size > 0 {
            self.add_entries(map.root, &mut found);
        }
        found
    }

    /// The items of a set, in an order that depends on the items only.
    pub fn items(&self, set: Collection) -> Vec<TermId> {
        self.entries(set).into_iter().map(|entry| entry.0).collect()
    }

    fn add_entries(&self, node: TermId, found: &mut Vec<Entry>) {
        match self.content(node) {
            Content::Branch { entries, items, .. } => {
                let (own, below) = items.split_at(2 * entries.count_ones() as usize);
                found.extend(pairs(own));
                for &tree in below {
                    self.add_entries(tree, found);
                }
            }
            Content::Bucket { items } => found.extend(pairs(items)),
            Content::Term(_) => unreachable!("a tree consists of branches and buckets"),
        }
    }

    fn insert(&mut self, map: Collection, key: TermId, value: TermId) -> Collection {
        if map.size == 0 {
            let root = self.single(0, (key, value));
            return Collection { size: 1, root, ..map };
        }
        let known = self.get(map, key);
        if known == Some(value) {
            return map;
        }
        let root = self.insert_below(map.root, 0, (key, value));
        Collection { size: map.size + u32::from(known.is_none()), root, ..map }
    }

    /// A branch with one entry. Only the top of a tree may be one.
    fn single(&mut self, level: u32, entry: Entry) -> TermId {
        let entries = place(self.hash(entry.0), level);
        self.add(Content::Branch { entries, branches: 0, items: &[entry.0, entry.1] })
    }

    fn insert_below(&mut self, node: TermId, level: u32, entry: Entry) -> TermId {
        let (mut entries, mut branches, mut items) = match self.content(node) {
            Content::Branch { entries, branches, items } => (entries, branches, items.to_vec()),
            Content::Bucket { items } => {
                let mut all: Vec<Entry> = pairs(items).filter(|old| old.0 != entry.0).collect();
                all.push(entry);
                return self.bucket(all);
            }
            Content::Term(_) => unreachable!("a tree consists of branches and buckets"),
        };
        let bit = place(self.hash(entry.0), level);
        let at = 2 * before(entries, bit);
        let first_tree = 2 * entries.count_ones() as usize;
        if branches & bit != 0 {
            let tree = first_tree + before(branches, bit);
            items[tree] = self.insert_below(items[tree], level + 1, entry);
        } else if entries & bit == 0 {
            entries |= bit;
            items.splice(at..at, [entry.0, entry.1]);
        } else if items[at] == entry.0 {
            items[at + 1] = entry.1;
        } else {
            // Two keys for one place: both move into a new tree below it.
            let tree = self.two(level + 1, (items[at], items[at + 1]), entry);
            items.insert(first_tree + before(branches, bit), tree);
            items.drain(at..at + 2);
            entries &= !bit;
            branches |= bit;
        }
        self.add(Content::Branch { entries, branches, items: &items })
    }

    /// A tree with two entries.
    fn two(&mut self, level: u32, a: Entry, b: Entry) -> TermId {
        if level == LEVELS {
            return self.bucket(vec![a, b]);
        }
        let (at_a, at_b) = (place(self.hash(a.0), level), place(self.hash(b.0), level));
        if at_a == at_b {
            let tree = self.two(level + 1, a, b);
            return self.add(Content::Branch { entries: 0, branches: at_a, items: &[tree] });
        }
        let (a, b) = if at_a < at_b { (a, b) } else { (b, a) };
        let items = [a.0, a.1, b.0, b.1];
        self.add(Content::Branch { entries: at_a | at_b, branches: 0, items: &items })
    }

    fn bucket(&mut self, mut entries: Vec<Entry>) -> TermId {
        entries.sort_unstable_by(|a, b| self.compare(a.0, b.0));
        let items: Vec<TermId> = entries.iter().flat_map(|entry| [entry.0, entry.1]).collect();
        self.add(Content::Bucket { items: &items })
    }

    fn remove(&mut self, map: Collection, key: TermId) -> Collection {
        if map.size == 0 {
            return map;
        }
        let size = map.size - 1;
        match self.remove_below(map.root, 0, key) {
            Rest::Unchanged => map,
            Rest::Empty => Collection { size, root: TermId(0), ..map },
            Rest::One(entry) => Collection { size, root: self.single(0, entry), ..map },
            Rest::Tree(root) => Collection { size, root, ..map },
        }
    }

    fn remove_below(&mut self, node: TermId, level: u32, key: TermId) -> Rest {
        let (mut entries, mut branches, mut items) = match self.content(node) {
            Content::Branch { entries, branches, items } => (entries, branches, items.to_vec()),
            Content::Bucket { items } => {
                let left: Vec<Entry> = pairs(items).filter(|entry| entry.0 != key).collect();
                return match left[..] {
                    _ if 2 * left.len() == items.len() => Rest::Unchanged,
                    [entry] => Rest::One(entry),
                    _ => Rest::Tree(self.bucket(left)),
                };
            }
            Content::Term(_) => unreachable!("a tree consists of branches and buckets"),
        };
        let bit = place(self.hash(key), level);
        let at = 2 * before(entries, bit);
        let tree = 2 * entries.count_ones() as usize + before(branches, bit);
        if entries & bit != 0 && items[at] == key {
            entries &= !bit;
            items.drain(at..at + 2);
        } else if branches & bit != 0 {
            match self.remove_below(items[tree], level + 1, key) {
                Rest::Unchanged => return Rest::Unchanged,
                Rest::Tree(below) => items[tree] = below,
                Rest::One(entry) => {
                    items.remove(tree);
                    items.splice(at..at, [entry.0, entry.1]);
                    branches &= !bit;
                    entries |= bit;
                }
                Rest::Empty => unreachable!("a tree below the top has at least two entries"),
            }
        } else {
            return Rest::Unchanged;
        }
        match (entries.count_ones(), branches) {
            (0, 0) => Rest::Empty,
            (1, 0) => Rest::One((items[0], items[1])),
            _ => Rest::Tree(self.add(Content::Branch { entries, branches, items: &items })),
        }
    }
}

/// The entries in a run of alternating keys and values.
fn pairs(items: &[TermId]) -> impl Iterator<Item = Entry> {
    items.as_chunks().0.iter().map(|&[key, value]| (key, value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeMap;

    const MAP: SortId = SortId(0);

    fn collection(store: &Store, term: TermId) -> Collection {
        match store.view(term) {
            View::Map(map) => map,
            other => panic!("not a map: {other:?}"),
        }
    }

    /// Builds a map by inserting these entries one after the other.
    fn build(store: &mut Store, entries: &[(i64, i64)]) -> TermId {
        let mut map = store.empty_map(MAP);
        for &(key, value) in entries {
            let (key, value) = (store.small_int(key), store.small_int(value));
            map = store.insert_entry(collection(store, map), key, value);
        }
        map
    }

    proptest! {
        /// Steps with a value insert, steps without one remove. With two bits of hash, most keys
        /// end up in buckets; with nine, trees of a few levels appear.
        #[test]
        fn a_map_has_one_form_however_it_was_built(
            steps in prop::collection::vec((0i64..40, prop::option::of(0i64..3)), 0..80),
            hash_mask in prop::sample::select(vec![0, 3, 0x1FF, u64::MAX]),
        ) {
            let mut store = Store::with_weak_hashes(hash_mask);
            let mut expected = BTreeMap::new();
            let mut map = store.empty_map(MAP);
            for (key, value) in steps {
                let at = store.small_int(key);
                let old = collection(&store, map);
                map = match value {
                    Some(value) => {
                        expected.insert(key, value);
                        let value = store.small_int(value);
                        store.insert_entry(old, at, value)
                    }
                    None => {
                        expected.remove(&key);
                        store.remove_entry(old, at)
                    }
                };
            }
            let last = collection(&store, map);
            prop_assert_eq!(last.size as usize, expected.len());
            prop_assert_eq!(store.entries(last).len(), expected.len());
            for key in 0..40 {
                let at = store.small_int(key);
                let value = expected.get(&key).map(|&value| store.small_int(value));
                prop_assert_eq!(store.get(last, at), value);
            }
            let forwards: Vec<_> = expected.iter().map(|(&key, &value)| (key, value)).collect();
            let backwards: Vec<_> = forwards.iter().rev().copied().collect();
            prop_assert_eq!(build(&mut store, &forwards), map);
            prop_assert_eq!(build(&mut store, &backwards), map);
        }

        #[test]
        fn whole_maps_are_put_together_like_their_entries(
            a in prop::collection::btree_map(0i64..9, 0i64..3, 0..6),
            b in prop::collection::btree_map(0i64..9, 0i64..3, 0..6),
        ) {
            let store = &mut Store::new();
            let mut build = |map: &BTreeMap<i64, i64>| {
                let entries: Vec<_> = map.iter().map(|(&key, &value)| (key, value)).collect();
                build(store, &entries)
            };
            let mut both = a.clone();
            both.extend(&b);
            let (both, map_a, map_b) = (build(&both), build(&a), build(&b));
            let (map_a, map_b) = (collection(store, map_a), collection(store, map_b));
            prop_assert_eq!(store.update(map_a, map_b), both);
            let shared = a.keys().any(|key| b.contains_key(key));
            prop_assert_eq!(store.join(map_a, map_b), (!shared).then_some(both));
        }
    }

    #[test]
    fn unknown_keys_are_found_and_unknown_values_are_not() {
        let store = &mut Store::new();
        let (one, unknown) = (store.small_int(1), store.unknown(MAP, "X", 0));
        let inside = store.list(MAP, &[one, unknown]);
        let empty = store.empty_map(MAP);
        assert!(!store.has_unknown_keys(collection(store, empty)));
        for (key, value, wanted) in
            [(one, one, false), (one, unknown, false), (unknown, one, true), (inside, one, true)]
        {
            let map = store.insert_entry(collection(store, empty), key, value);
            assert_eq!(store.has_unknown_keys(collection(store, map)), wanted);
        }
    }

    #[test]
    fn a_set_keeps_each_item_once() {
        let mut store = Store::new();
        let set = store.empty_set(MAP);
        let (one, two) = (store.small_int(1), store.small_int(2));
        let as_set = |store: &Store, term| match store.view(term) {
            View::Set(set) => set,
            other => panic!("not a set: {other:?}"),
        };
        let first = store.insert_item(as_set(&store, set), one);
        let both = store.insert_item(as_set(&store, first), two);
        assert_eq!(store.insert_item(as_set(&store, both), one), both);
        assert!(store.contains(as_set(&store, both), two));
        assert_eq!(store.items(as_set(&store, both)).len(), 2);
        let second = store.insert_item(as_set(&store, set), two);
        assert_eq!(store.union(as_set(&store, first), as_set(&store, second)), both);
        assert_eq!(store.union(as_set(&store, both), as_set(&store, first)), both);
        assert_eq!(store.remove_item(as_set(&store, both), two), first);
        assert_eq!(store.remove_item(as_set(&store, first), one), set);
    }
}
