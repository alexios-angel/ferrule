//! Copies the terms that are still needed, and throws the others away.

use super::{Store, number};
use crate::TermId;
use crate::content::Content;

impl Store {
    /// The terms from number `first` on that the roots are made of.
    fn needed(&self, first: u32, roots: &[TermId]) -> Needed {
        let mut needed = Needed::new(first, self.len());
        let mut pending = roots.to_vec();
        while let Some(term) = pending.pop() {
            if needed.add(term) {
                pending.extend_from_slice(self.content(term).children());
            }
        }
        needed.count();
        needed
    }

    /// Copies some terms from another store on the same base, and gives their numbers here.
    pub fn import<T: AsMut<[TermId]>>(&mut self, from: &Store, mut terms: T) -> T {
        self.copy_needed(from, from.first, terms.as_mut(), |store, content, mark| {
            store.find(&content, mark).unwrap_or_else(|| store.add_new(content, mark))
        });
        terms
    }

    /// Copies the terms from number `first` on that the roots are made of, and gives the roots their
    /// new numbers. `add` adds one of them, and gets its mark as well, which is the same everywhere.
    fn copy_needed(
        &mut self,
        from: &Store,
        first: u32,
        roots: &mut [TermId],
        add: impl Fn(&mut Store, Content, u64) -> TermId,
    ) {
        let needed = from.needed(first, roots);
        let (mut copies, mut children) = (Vec::with_capacity(needed.len()), Vec::new());
        // A term is always made after its parts, so its number is larger than theirs.
        for term in needed.terms() {
            let content = from.content(term);
            let new = |child: &TermId| needed.place(*child).map_or(*child, |place| copies[place]);
            children.clear();
            children.extend(content.children().iter().map(new));
            copies.push(add(self, content.with_children(&children), from.mark(term)));
        }
        for root in roots {
            *root = needed.place(*root).map_or(*root, |place| copies[place]);
        }
    }

    /// Throws away the terms that were added after the first `kept` ones and that the roots aren't
    /// made of. The roots may get new numbers, but the first `kept` terms always keep theirs.
    ///
    /// A run cleans up often, so `spare` holds the emptied tables from one time to the next.
    pub fn collect(&mut self, kept: usize, roots: &mut [TermId], spare: &mut Option<Store>) {
        let mut fresh = spare.take().unwrap_or_else(|| Store::with(self.base.clone(), self.first));
        let newer = number(kept).max(self.first);
        // They are added in the same order as before, so the older ones end up in the same place.
        for term in (self.first..newer).map(TermId) {
            fresh.add_new(self.content(term), self.mark(term));
        }
        fresh.copy_needed(self, newer, roots, Store::add_new);
        let mut old = std::mem::replace(self, fresh);
        old.clear();
        *spare = Some(old);
    }
}

/// Some terms of a store, as one bit for each term from number `first` on.
struct Needed {
    first: u32,
    bits: Vec<u64>,
    /// How many of them come before each word of `bits`. The last number says how many there are.
    before: Vec<u32>,
}

impl Needed {
    fn new(first: u32, end: usize) -> Needed {
        let words = (end - first as usize).div_ceil(64);
        Needed { first, bits: vec![0; words], before: Vec::with_capacity(words + 1) }
    }

    /// The word and the bit of a term. None if its number is below `first`.
    fn locate(&self, term: TermId) -> Option<(usize, u64)> {
        let place = term.0.checked_sub(self.first)?;
        Some((place as usize / 64, 1 << (place % 64)))
    }

    /// Adds a term. False if it was there already, or isn't one of those that count.
    fn add(&mut self, term: TermId) -> bool {
        let Some((word, bit)) = self.locate(term) else { return false };
        let is_new = self.bits[word] & bit == 0;
        self.bits[word] |= bit;
        is_new
    }

    /// Has to be called once all of them are there.
    fn count(&mut self) {
        let mut sum = 0;
        self.before.push(0);
        for word in &self.bits {
            sum += word.count_ones();
            self.before.push(sum);
        }
    }

    fn len(&self) -> usize {
        self.before[self.bits.len()] as usize
    }

    /// How many of them come before this one, if it is one of them.
    fn place(&self, term: TermId) -> Option<usize> {
        let (word, bit) = self.locate(term)?;
        let own = self.bits[word];
        (own & bit != 0).then(|| (self.before[word] + (own & (bit - 1)).count_ones()) as usize)
    }

    /// All of them, in the order of their numbers.
    fn terms(&self) -> impl Iterator<Item = TermId> {
        (self.first..).step_by(64).zip(&self.bits).flat_map(|(first, &word)| {
            let mut left = word;
            std::iter::from_fn(move || {
                let next = (left != 0).then(|| TermId(first + left.trailing_zeros()));
                left &= left.wrapping_sub(1);
                next
            })
        })
    }
}
