//! Maps and lists in the store, as a recording uses them.

use super::values::{Now, Origin};
use ferrule_term::{Collection, SortId, Store, TermId, View};

pub(super) fn collection(store: &Store, map: TermId) -> Collection {
    match store.view(map) {
        View::Map(map) => map,
        _ => unreachable!("only maps are recorded as maps"),
    }
}

pub(super) fn items(store: &Store, list: TermId) -> &[TermId] {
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
