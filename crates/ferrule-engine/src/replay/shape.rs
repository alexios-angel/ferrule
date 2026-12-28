//! What two configurations have in common when they differ only in their integers and strings, and in
//! parts that nobody has looked at.

use crate::engine::Engine;
use ferrule_kore::SortKind;
use ferrule_term::{Collection, Int, SortId, Store, SymbolId, TermId, View};
use hashbrown::{HashMap, HashSet};
use std::rc::Rc;

/// How much room a thread has to have left, and how much it gets if it hasn't.
const STACK: (usize, usize) = (64 << 10, 1 << 20);

/// The name of a hole for an integer that isn't small. That is a term like others.
const WIDE: &str = "wide";

/// Whether this stands for an integer that isn't small. The names of all these start alike.
pub(super) fn is_wide(store: &Store, unknown: TermId) -> bool {
    let View::Unknown { name, .. } = store.view(unknown) else { return false };
    matches!(store.view(name), View::String(name) if name.starts_with(&WIDE[..1]))
}

/// Takes the integers out of configurations, and puts others in.
///
/// The keys of maps and the items of sets stay as they are, because the order of the others depends
/// on them. That is no problem for the only key or item. A list, and a map from integers, goes into a
/// hole as a whole.
pub(super) struct Shapes {
    int: SortId,
    /// The symbol that puts an item before the rest of a continuation, if there is one, and the
    /// sort of that rest.
    sequence: Option<(SymbolId, SortId)>,
    /// The text of the program that runs. It never changes, so it has no holes.
    text: Rc<HashSet<TermId>>,
    /// The sorts of strings and bytes, if there are any.
    sorts: [Option<SortId>; 2],
    closed: HashMap<TermId, TermId>,
    open: HashMap<TermId, TermId>,
}

impl Shapes {
    pub(super) fn new(engine: &Engine, int: SortId) -> Shapes {
        let sequence = engine.find("kseq");
        let sequence = sequence.map(|symbol| (symbol, engine.definition().symbol(symbol).args[1]));
        let sorts = [SortKind::String, SortKind::Bytes];
        let sorts = sorts.map(|kind| engine.definition().sort_with(kind));
        let (closed, open) = (HashMap::new(), HashMap::new());
        Shapes { int, sequence, text: Rc::default(), sorts, closed, open }
    }

    /// Says what the text of the program is.
    pub(super) fn set_text(&mut self, text: Rc<HashSet<TermId>>) {
        self.text = text;
    }

    /// Forgets the terms that it has seen, because they get other numbers.
    pub(super) fn forget(&mut self) {
        self.closed.clear();
        self.open.clear();
    }

    fn hole(store: &mut Store, sort: SortId) -> TermId {
        store.unknown(sort, "hole", 0)
    }

    /// The term with a hole for each integer, string and so on, and for each part that isn't known.
    /// None if there is something unknown where no hole can be.
    pub(super) fn closed(&mut self, store: &mut Store, term: TermId) -> Option<TermId> {
        if let Some(&done) = self.closed.get(&term) {
            return Some(done);
        }
        let shape = match store.view(term) {
            _ if self.text.contains(&term) => term,
            View::Int(Int::Small(_)) => Shapes::hole(store, self.int),
            View::Int(Int::Big(_)) => store.unknown(self.int, WIDE, 0),
            View::Unknown { .. } if is_wide(store, term) => store.unknown(self.int, WIDE, 0),
            View::Unknown { sort, .. } | View::List { sort, .. } => Shapes::hole(store, sort),
            View::String(_) => self.sorts[0].map_or(term, |sort| Shapes::hole(store, sort)),
            View::Bytes(_) => self.sorts[1].map_or(term, |sort| Shapes::hole(store, sort)),
            View::Map(map) if self.is_memory(store, map) => Shapes::hole(store, map.sort),
            _ => {
                let own = &mut |store: &mut Store, part| self.closed(store, part);
                stacker::maybe_grow(STACK.0, STACK.1, || with_parts(store, term, own))?
            }
        };
        self.closed.insert(term, shape);
        Some(shape)
    }

    /// Whether a map goes from integers to something else, as the memory of a program does. Where
    /// things are in it differs from round to round, so all of it goes into one hole.
    fn is_memory(&self, store: &Store, map: Collection) -> bool {
        let is_integer = |key| match store.view(key) {
            View::Int(_) => true,
            View::Unknown { sort, .. } => sort == self.int,
            _ => false,
        };
        // Usually all keys are of one kind, so one of them says enough.
        map.size > 1 && store.first_key(map).is_some_and(is_integer)
    }

    /// The same, but with another hole for whatever comes after the first item of a continuation.
    /// So a loop has the same shape in every round, even if each of them leaves something behind.
    pub(super) fn open(&mut self, store: &mut Store, term: TermId) -> Option<TermId> {
        if let Some(&done) = self.open.get(&term) {
            return Some(done);
        }
        let shape = match store.view(term) {
            View::App { symbol, args } if self.sequence.is_some_and(|(own, _)| own == symbol) => {
                let first = args[0];
                let first = self.closed(store, first)?;
                let rest = Shapes::hole(store, self.sequence.expect("it was compared").1);
                store.app(symbol, &[first, rest])
            }
            View::App { .. } => {
                let own = &mut |store: &mut Store, part| self.open(store, part);
                stacker::maybe_grow(STACK.0, STACK.1, || with_parts(store, term, own))?
            }
            View::Set(cells) | View::Map(cells) if cells.size == 1 => {
                let own = &mut |store: &mut Store, part| self.open(store, part);
                with_parts(store, term, own)?
            }
            _ => self.closed(store, term)?,
        };
        self.open.insert(term, shape);
        Some(shape)
    }

    /// Whatever comes after the first item of each continuation that `open` has cut.
    pub(super) fn rests(&self, store: &Store, term: TermId) -> Vec<TermId> {
        let (mut rests, mut open) = (Vec::new(), vec![term]);
        while let Some(term) = open.pop() {
            match store.view(term) {
                View::App { symbol, args } => match self.sequence {
                    Some((own, _)) if own == symbol => rests.push(args[1]),
                    _ => open.extend(args),
                },
                View::Set(cells) | View::Map(cells) if cells.size == 1 => {
                    open.extend(store.parts(term));
                }
                _ => {}
            }
        }
        rests
    }

    /// Whether each of these ends with the old one.
    pub(super) fn all_end_with(&self, store: &Store, rests: &[TermId], old: &[TermId]) -> bool {
        rests.iter().zip(old).all(|(&rest, &old)| self.ends_with(store, rest, old))
    }

    /// Whether a continuation ends with another one, not far from its start.
    fn ends_with(&self, store: &Store, mut rest: TermId, end: TermId) -> bool {
        const FAR: usize = 64;
        for _ in 0..FAR {
            if rest == end {
                return true;
            }
            match store.view(rest) {
                View::App { symbol, args: &[_, next] }
                    if self.sequence.is_some_and(|(own, _)| own == symbol) =>
                {
                    rest = next;
                }
                _ => return false,
            }
        }
        false
    }

    /// The configuration with other terms in the holes of its shape, one after the other.
    pub(super) fn fill(
        store: &mut Store,
        shape: TermId,
        next: &mut dyn FnMut(&mut Store, TermId) -> TermId,
    ) -> TermId {
        if let View::Unknown { .. } = store.view(shape) {
            return next(store, shape);
        }
        if !store.has_unknowns(shape) {
            return shape;
        }
        let own = &mut |store: &mut Store, part| Some(Shapes::fill(store, part, next));
        let filled = stacker::maybe_grow(STACK.0, STACK.1, || with_parts(store, shape, own));
        filled.expect("a shape has holes only where they can be")
    }
}

/// What a term has in the holes of its shape. None if there are more than `most`.
pub(super) fn in_holes(
    store: &Store,
    term: TermId,
    shape: TermId,
    most: usize,
) -> Option<Vec<TermId>> {
    let (mut found, mut open) = (Vec::new(), vec![(term, shape)]);
    while let Some((term, shape)) = open.pop() {
        if matches!(store.view(shape), View::Unknown { .. }) {
            found.push(term);
        } else if store.has_unknowns(shape) {
            let both = store.parts(term).into_iter().zip(store.parts(shape));
            // The keys of a larger map are the same in both, and have no holes.
            open.extend(both.rev());
        }
        if found.len() > most {
            return None;
        }
    }
    Some(found)
}

/// The term with other parts. `new` gets each part that can have holes.
fn with_parts(
    store: &mut Store,
    term: TermId,
    new: &mut dyn FnMut(&mut Store, TermId) -> Option<TermId>,
) -> Option<TermId> {
    let mut parts = store.parts(term);
    let view = store.view(term);
    let is_large = match view {
        View::Set(set) | View::Map(set) => set.size > 1,
        _ => false,
    };
    let keys = if matches!(view, View::Map(_)) { 2 } else { 1 };
    if is_large && parts.iter().step_by(keys).any(|&key| store.has_unknowns(key)) {
        return None;
    }
    if is_large && keys == 1 {
        return Some(term);
    }
    let mut changed = false;
    for (place, part) in parts.iter_mut().enumerate() {
        if !(is_large && place % 2 == 0) {
            let old = std::mem::replace(part, new(store, *part)?);
            changed |= old != *part;
        }
    }
    Some(if changed { rebuilt(store, term, &parts) } else { term })
}

/// The term with these parts instead of its own. A larger map has the same keys as before.
fn rebuilt(store: &mut Store, term: TermId, parts: &[TermId]) -> TermId {
    match store.view(term) {
        View::App { symbol, .. } => store.app(symbol, parts),
        View::Set(set) => {
            let empty = store.empty_set(set.sort);
            let View::Set(empty) = store.view(empty) else { unreachable!("it is a set") };
            store.insert_item(empty, parts[0])
        }
        View::Map(map) => {
            let mut result = if map.size > 1 { term } else { store.empty_map(map.sort) };
            for entry in parts.as_chunks::<2>().0 {
                let View::Map(map) = store.view(result) else { unreachable!("it is a map") };
                result = store.insert_entry(map, entry[0], entry[1]);
            }
            result
        }
        _ => unreachable!("nothing else has parts"),
    }
}
