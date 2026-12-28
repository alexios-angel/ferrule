//! How young terms grow up.

use super::{Kind, NOTHING, Young};
use crate::replay::collections::collection;
use crate::replay::words::{Meaning, Word, meaning, old};
use ferrule_term::{SortId, Store, TermId, View};

impl Young {
    /// The term in the store for a word. It is put there if it is young.
    pub(in crate::replay) fn grow(&mut self, store: &mut Store, word: Word) -> TermId {
        if let Some(term) = old(store, word) {
            return term;
        }
        let mut open = vec![word];
        while let Some(&next) = open.last() {
            if self.grown.contains_key(&next) {
                open.pop();
                continue;
            }
            let before = open.len();
            self.add_missing(next, &mut open);
            if open.len() == before {
                let term = self.build(store, next);
                self.grown.insert(next, term);
                open.pop();
            }
        }
        self.grown[&word]
    }

    /// The parts of a young term that have to grow up before it can.
    fn add_missing(&self, word: Word, open: &mut Vec<Word>) {
        let is_missing = |part: &Word| {
            matches!(meaning(*part), Meaning::Young(_) | Meaning::Changed(..))
                && !self.grown.contains_key(part)
        };
        match meaning(word) {
            Meaning::Young(at) => {
                let value = self.values[at as usize];
                if let Kind::App(_) = value.kind {
                    open.extend(self.parts(value).iter().filter(|part| is_missing(part)));
                } else {
                    let Flat { front, back, .. } = self.flat(word);
                    open.extend(front.iter().chain(&back).filter(|part| is_missing(part)));
                }
            }
            Meaning::Changed(map, changes) => {
                let changed = self.maps[map as usize].after(changes).into_iter();
                let values = changed.map(|(_, value)| value).filter(|&value| value != NOTHING);
                open.extend(values.filter(is_missing));
            }
            _ => unreachable!("only young terms grow up"),
        }
    }

    /// Puts a term into the store whose parts are all there.
    fn build(&self, store: &mut Store, word: Word) -> TermId {
        match meaning(word) {
            Meaning::Young(at) => {
                let value = self.values[at as usize];
                match value.kind {
                    Kind::App(symbol) => {
                        let args = self.terms(store, self.parts(value));
                        store.app(symbol, &args)
                    }
                    Kind::List(list) => self.build_list(store, list.sort, word),
                }
            }
            Meaning::Changed(map, changes) => self.build_map(store, map, changes),
            _ => unreachable!("only young terms grow up"),
        }
    }

    /// The terms for some words that have grown up already.
    fn terms<'w>(
        &self,
        store: &mut Store,
        words: impl IntoIterator<Item = &'w Word>,
    ) -> Vec<TermId> {
        let term = |word: &Word| self.grown.get(word).copied().or_else(|| old(store, *word));
        words.into_iter().map(term).map(|term| term.expect("the parts come first")).collect()
    }

    fn build_list(&self, store: &mut Store, sort: SortId, list: Word) -> TermId {
        let Flat { front, middle, back } = self.flat(list);
        let (mut items, back) = (self.terms(store, &front), self.terms(store, &back));
        if let Some((list, [front, back])) = middle {
            let View::List { items: all, .. } = store.view(list) else {
                unreachable!("only lists have items")
            };
            items.extend_from_slice(&all[front as usize..all.len() - back as usize]);
        }
        items.extend(back);
        store.list(sort, &items)
    }

    fn build_map(&self, store: &mut Store, map: u32, changes: u32) -> TermId {
        let map = &self.maps[map as usize];
        let changed = map.after(changes);
        let (gone, put): (Vec<_>, Vec<_>) =
            changed.into_iter().partition(|&(_, value)| value == NOTHING);
        let keys = self.terms(store, put.iter().map(|(key, _)| key));
        let values = self.terms(store, put.iter().map(|(_, value)| value));
        let put: Vec<(TermId, TermId)> = keys.into_iter().zip(values).collect();
        let whole = store.insert_entries(map.base, &put);
        let gone = self.terms(store, gone.iter().map(|(key, _)| key));
        gone.into_iter().fold(whole, |whole, key| store.remove_entry(collection(store, whole), key))
    }

    /// Takes a list apart, whatever other young lists it was made of.
    fn flat(&self, list: Word) -> Flat {
        let (mut word, mut front, mut backs) = (list, Vec::new(), Vec::new());
        let mut cut = [0, 0];
        let middle = loop {
            let Some((list, parts)) = self.list(word) else { break Some(word) };
            front.extend_from_slice(&parts[..list.front as usize]);
            let Some(inside) = list.middle else {
                front.extend_from_slice(parts);
                break None;
            };
            backs.push(&parts[list.front as usize + 1..]);
            (word, cut) = (parts[list.front as usize], inside);
        };
        let middle = middle.map(|word| match meaning(word) {
            Meaning::Old(list) => (list, cut),
            _ => unreachable!("only lists have items"),
        });
        Flat { front, middle, back: backs.into_iter().rev().flatten().copied().collect() }
    }
}

/// The items of a young list.
struct Flat {
    front: Vec<Word>,
    /// The list in the store that is in its middle, without so many items at each end.
    middle: Option<(TermId, [u32; 2])>,
    back: Vec<Word>,
}
