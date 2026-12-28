//! Lists in a recording. The calls of a program are one, for example.

use super::Recording;
use crate::replay::collections::items;
use crate::replay::values::{Operand, Operation, Origin, Question};
use ferrule_term::{SortId, Store, TermId, View};

/// A list as far as it is known: items, maybe a list that isn't known, and more items. If there is no
/// such list, all items are in `front`.
#[derive(Default)]
struct Pieces {
    front: Vec<Operand>,
    middle: Option<Operand>,
    back: Vec<Operand>,
}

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
    pub(super) fn size(&mut self, store: &mut Store, of: Operand) -> Option<TermId> {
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
    pub(super) fn item(&mut self, store: &mut Store, list: TermId, place: i64) -> Option<TermId> {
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
    pub(super) fn range(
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
    pub(super) fn concat(&mut self, store: &mut Store, a: TermId, b: TermId) -> Option<TermId> {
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
