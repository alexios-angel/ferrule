//! Young lists.

use super::{Kind, List, Young};
use crate::replay::collections::item;
use crate::replay::words::{Meaning, Word, meaning, to_word};
use ferrule_term::{SortId, Store, View};

impl Young {
    /// Items put together. The part at `middle`, counted from one, is a list itself; 0 if none is.
    pub(in crate::replay) fn join(
        &mut self,
        store: &mut Store,
        sort: SortId,
        parts: impl IntoIterator<Item = Word>,
        middle: u32,
    ) -> Word {
        let list = List { sort, size: 0, front: middle.saturating_sub(1), middle: None };
        let word = self.add(Kind::List(list), parts);
        let at = self.values.len() - 1;
        let parts = self.parts(self.values[at]);
        let own = parts.len() as u32;
        let inside = (middle > 0).then(|| parts[list.front as usize]);
        let size = inside.map_or(own, |inside| own - 1 + self.size(store, inside) as u32);
        let middle = inside.map(|_| [0, 0]);
        self.values[at].kind = Kind::List(List { size, middle, ..list });
        word
    }

    /// A young list and its parts.
    pub(super) fn list(&self, word: Word) -> Option<(List, &[Word])> {
        let Meaning::Young(at) = meaning(word) else { return None };
        let value = self.values[at as usize];
        match value.kind {
            Kind::List(list) => Some((list, self.parts(value))),
            Kind::App(_) => None,
        }
    }

    /// An item of a list, counted from the end if the number is negative.
    pub(in crate::replay) fn item(&self, store: &Store, list: Word, place: i32) -> Word {
        let (mut word, mut place) = (list, place);
        // How many items come before it, and how many after it.
        let mut around = self.list(word).map_or([0, 0], |(list, _)| {
            let front = if place < 0 { list.size - place.unsigned_abs() } else { place as u32 };
            [front, list.size - 1 - front]
        });
        while let Some((list, parts)) = self.list(word) {
            let Some(cut) = list.middle else { return parts[around[0] as usize] };
            let own = [list.front, parts.len() as u32 - 1 - list.front];
            if around[0] < own[0] {
                return parts[around[0] as usize];
            }
            if around[1] < own[1] {
                return parts[parts.len() - 1 - around[1] as usize];
            }
            around = [0, 1].map(|end| around[end] - own[end] + cut[end]);
            (word, place) = (parts[list.front as usize], around[0] as i32);
        }
        let Meaning::Old(list) = meaning(word) else { unreachable!("only lists have items") };
        to_word(store, item(store, list, place))
    }

    /// A list without so many items at each end.
    pub(in crate::replay) fn range(
        &mut self,
        store: &mut Store,
        list: Word,
        cut: [u32; 2],
    ) -> Word {
        let size = self.size(store, list) as u32 - cut[0] - cut[1];
        let (mut word, mut cut) = (list, cut);
        while cut != [0, 0] {
            let Some((list, parts)) = self.list(word) else {
                let list = List { sort: sort(store, word), size, front: 0, middle: Some(cut) };
                return self.add(Kind::List(list), [word]);
            };
            let Some(inside) = list.middle else {
                let left = parts[cut[0] as usize..parts.len() - cut[1] as usize].to_vec();
                return self.add(Kind::List(List { size, front: 0, ..list }), left);
            };
            let own = [list.front, parts.len() as u32 - 1 - list.front];
            let left = [0, 1].map(|end| own[end].saturating_sub(cut[end]));
            let deeper = [0, 1].map(|end| cut[end].saturating_sub(own[end]));
            let middle = parts[list.front as usize];
            if left == [0, 0] {
                (word, cut) = (middle, [inside[0] + deeper[0], inside[1] + deeper[1]]);
            } else if deeper == [0, 0] {
                let front = list.front as usize;
                let left = parts[front - left[0] as usize..=front + left[1] as usize].to_vec();
                let front = list.front.saturating_sub(cut[0]);
                return self.add(Kind::List(List { size, front, ..list }), left);
            } else {
                // ponytail: a list that shrinks at one end and grows at the other is copied here
                let whole = self.grow(store, word);
                word = to_word(store, whole);
            }
        }
        word
    }
}

/// The sort of a list in the store.
fn sort(store: &Store, list: Word) -> SortId {
    let Meaning::Old(list) = meaning(list) else { unreachable!("it isn't young") };
    let View::List { sort, .. } = store.view(list) else { unreachable!("only lists have items") };
    sort
}
