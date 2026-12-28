//! Terms with unknowns inside.

use super::Store;
use crate::content::UNKNOWN_INSIDE;
use crate::{TermId, View};
use hashbrown::HashMap;

impl Store {
    /// Whether there is an unknown anywhere inside.
    pub fn has_unknowns(&self, term: TermId) -> bool {
        self.mark(term) & UNKNOWN_INSIDE != 0
    }

    /// Whether two terms that aren't the same can still turn out to be equal, because of unknowns.
    pub fn may_be_equal(&self, a: TermId, b: TermId) -> bool {
        if a == b {
            return true;
        }
        if !self.has_unknowns(a) && !self.has_unknowns(b) {
            return false;
        }
        match (self.view(a), self.view(b)) {
            // A machine integer is never anything else, nor one of another width.
            (View::Unknown { width, .. }, other) | (other, View::Unknown { width, .. })
                if width > 0 =>
            {
                match other {
                    View::Bits(bits) => bits.width == width,
                    View::Unknown { width: other, .. } => other == width || other == 0,
                    _ => false,
                }
            }
            (View::Unknown { .. }, _) | (_, View::Unknown { .. }) => true,
            (View::App { symbol, args }, View::App { symbol: other, args: others }) => {
                symbol == other && self.may_all_be_equal(args, others)
            }
            (View::List { items, .. }, View::List { items: others, .. }) => {
                self.may_all_be_equal(items, others)
            }
            (View::Set(_), View::Set(_)) => true,
            (View::Map(a), View::Map(b)) => a.size == b.size,
            _ => false,
        }
    }

    // ponytail: this follows terms by recursion, so an unknown at the bottom of a very deep one
    // could fill the stack. The callers compare values, and those are flat.
    fn may_all_be_equal(&self, a: &[TermId], b: &[TermId]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(&a, &b)| self.may_be_equal(a, b))
    }

    /// Puts another term in the place of each unknown. `None` if two keys of a map or two items of a
    /// set become the same.
    pub fn replace_unknowns(
        &mut self,
        term: TermId,
        new: &mut dyn FnMut(&mut Store, TermId) -> TermId,
    ) -> Option<TermId> {
        let mut copies: HashMap<TermId, TermId> = HashMap::new();
        let mut open = vec![term];
        while let Some(&next) = open.last() {
            let parts = if self.has_unknowns(next) { self.parts(next) } else { Vec::new() };
            let missing = parts.iter().copied().filter(|part| !copies.contains_key(part));
            let missing: Vec<TermId> = missing.collect();
            if missing.is_empty() && !copies.contains_key(&next) {
                let parts: Vec<TermId> = parts.iter().map(|part| copies[part]).collect();
                let copy = self.with_parts(next, &parts, new)?;
                copies.insert(next, copy);
            }
            if missing.is_empty() {
                open.pop();
            }
            open.extend(missing);
        }
        Some(copies[&term])
    }

    fn with_parts(
        &mut self,
        term: TermId,
        parts: &[TermId],
        new: &mut dyn FnMut(&mut Store, TermId) -> TermId,
    ) -> Option<TermId> {
        if !self.has_unknowns(term) {
            return Some(term);
        }
        match self.view(term) {
            View::Unknown { .. } => Some(new(self, term)),
            View::App { symbol, .. } => Some(self.app(symbol, parts)),
            View::List { sort, .. } => Some(self.list(sort, parts)),
            View::Set(set) => {
                let mut copy = self.empty_set(set.sort);
                for &item in parts {
                    let View::Set(inside) = self.view(copy) else { unreachable!("it is a set") };
                    copy = self.insert_item(inside, item);
                }
                let View::Set(all) = self.view(copy) else { unreachable!("it is a set") };
                (all.size == set.size).then_some(copy)
            }
            View::Map(map) => {
                let mut copy = self.empty_map(map.sort);
                for entry in parts.as_chunks::<2>().0 {
                    let View::Map(inside) = self.view(copy) else { unreachable!("it is a map") };
                    copy = self.insert_entry(inside, entry[0], entry[1]);
                }
                let View::Map(all) = self.view(copy) else { unreachable!("it is a map") };
                (all.size == map.size).then_some(copy)
            }
            _ => Some(term),
        }
    }
}
