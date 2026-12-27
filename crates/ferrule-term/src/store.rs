//! The store: every distinct term once, each with a number.

use crate::content::{Collection, Content, UNKNOWN_INSIDE, Word, kind};
use crate::{Bits, Int, SortId, SymbolId, TermId, View};
use hashbrown::{HashMap, HashTable};
use num_bigint::{BigInt, BigUint};
use std::cmp::Ordering;
use std::sync::Arc;

/// Keeps each distinct term once and gives it a number.
///
/// A store can stand on another one, which then never changes. So the terms of a definition are
/// built once and shared by every question about it, on every thread, without a lock. The store on
/// top belongs to one question.
pub struct Store {
    base: Option<Arc<Store>>,
    /// The number of this store's first term. All smaller numbers belong to the base.
    first: u32,
    nodes: Vec<Node>,
    /// For each node its hash, and whether an unknown is inside.
    marks: Vec<u64>,
    children: Vec<TermId>,
    text: String,
    bytes: Vec<u8>,
    integers: Vec<BigInt>,
    words: Vec<BigUint>,
    /// About how many bytes the big numbers use.
    number_bytes: usize,
    /// Finds a node by its content.
    index: HashTable<u32>,
    hash_mask: u64,
}

/// How a node is kept: 16 bytes, with anything longer in a side table.
#[derive(Clone, Copy)]
enum Node {
    App { symbol: SymbolId, args: Span },
    Bool(bool),
    Int(i64),
    BigInt(u32),
    Bits { width: u32, value: u64 },
    WideBits { width: u32, value: u32 },
    String(Span),
    Bytes(Span),
    Token { sort: SortId, text: TermId },
    Unknown { sort: SortId, name: TermId, width: u32 },
    List { sort: SortId, items: Span },
    Set(Collection),
    Map(Collection),
    Branch { entries: u16, branches: u16, items: Span },
    Bucket { items: Span },
}

/// A piece of a side table.
#[derive(Clone, Copy)]
struct Span {
    start: u32,
    len: u32,
}

impl Span {
    fn of<T>(self, table: &[T]) -> &[T] {
        &table[self.start as usize..][..self.len as usize]
    }

    /// Adds `items` to the end of `table`.
    fn add<T: Copy>(table: &mut Vec<T>, items: &[T]) -> Span {
        let start = number(table.len());
        table.extend_from_slice(items);
        Span { start, len: number(items.len()) }
    }
}

/// A length as a `u32`. The memory limit stops a store long before this could fail.
pub(crate) fn number(length: usize) -> u32 {
    u32::try_from(length).expect("a store holds fewer than 2^32 things")
}

/// About how many bytes a big number with this many bits uses.
fn number_bytes(bits: u64) -> usize {
    bits as usize / 8 + 32
}

impl Default for Store {
    fn default() -> Self {
        Store::new()
    }
}

impl Store {
    /// A store that holds only `false` and `true`.
    pub fn new() -> Store {
        let mut store = Store::with(None, 0);
        assert_eq!(store.add(Content::Term(View::Bool(false))), TermId::FALSE);
        assert_eq!(store.add(Content::Term(View::Bool(true))), TermId::TRUE);
        store
    }

    /// An empty store on top of `base`. The terms of the base are in it, with the same numbers.
    pub fn above(base: Arc<Store>) -> Store {
        let first = number(base.len());
        Store::with(Some(base), first)
    }

    fn with(base: Option<Arc<Store>>, first: u32) -> Store {
        let hash_mask = base.as_ref().map_or(u64::MAX, |base| base.hash_mask);
        Store {
            base,
            first,
            nodes: Vec::new(),
            marks: Vec::new(),
            children: Vec::new(),
            text: String::new(),
            bytes: Vec::new(),
            integers: Vec::new(),
            words: Vec::new(),
            number_bytes: 0,
            index: HashTable::new(),
            hash_mask,
        }
    }

    /// Forgets the terms of this layer, but keeps the room that its tables have.
    fn clear(&mut self) {
        self.nodes.clear();
        self.marks.clear();
        self.children.clear();
        self.text.clear();
        self.bytes.clear();
        self.integers.clear();
        self.words.clear();
        self.number_bytes = 0;
        self.index.clear();
    }

    /// A store whose hashes have only a few bits, to test what happens when keys share one.
    #[cfg(test)]
    pub(crate) fn with_weak_hashes(hash_mask: u64) -> Store {
        Store { hash_mask, ..Store::new() }
    }

    /// How many terms there are, with those of the base.
    #[allow(clippy::len_without_is_empty, reason = "a store always holds the two Booleans")]
    pub fn len(&self) -> usize {
        self.first as usize + self.nodes.len()
    }

    /// About how many bytes this store uses, without its base.
    pub fn bytes_used(&self) -> usize {
        // A node, its mark and its place in the index. The index is at most 7/8 full.
        self.nodes.len() * (size_of::<Node>() + size_of::<u64>() + 2 * size_of::<u32>())
            + self.children.len() * size_of::<TermId>()
            + self.text.len()
            + self.bytes.len()
            + self.number_bytes
    }

    /// The layer that holds this term, and the term's place in it.
    #[inline]
    fn locate(&self, term: TermId) -> (&Store, usize) {
        match &self.base {
            Some(base) if term.0 < self.first => base.locate(term),
            _ => (self, (term.0 - self.first) as usize),
        }
    }

    #[inline]
    pub(crate) fn mark(&self, term: TermId) -> u64 {
        let (layer, place) = self.locate(term);
        layer.marks[place]
    }

    pub(crate) fn weaken(&self, hash: u64) -> u64 {
        hash & self.hash_mask
    }

    /// The hash of a term. It depends on the content only, never on the order of building.
    pub fn hash(&self, term: TermId) -> u64 {
        self.mark(term) & !UNKNOWN_INSIDE
    }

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

    #[inline]
    pub(crate) fn content(&self, term: TermId) -> Content<'_> {
        let (layer, place) = self.locate(term);
        let view = match layer.nodes[place] {
            Node::App { symbol, args } => View::App { symbol, args: args.of(&layer.children) },
            Node::Bool(value) => View::Bool(value),
            Node::Int(value) => View::Int(Int::Small(value)),
            Node::BigInt(at) => View::Int(Int::Big(&layer.integers[at as usize])),
            Node::Bits { width, value } => View::Bits(Bits { width, value: Word::Small(value) }),
            Node::WideBits { width, value } => {
                View::Bits(Bits { width, value: Word::Big(&layer.words[value as usize]) })
            }
            Node::String(Span { start, len }) => {
                View::String(&layer.text[start as usize..][..len as usize])
            }
            Node::Bytes(bytes) => View::Bytes(bytes.of(&layer.bytes)),
            Node::Token { sort, text } => View::Token { sort, text },
            Node::Unknown { sort, name, width } => View::Unknown { sort, name, width },
            Node::List { sort, items } => View::List { sort, items: items.of(&layer.children) },
            Node::Set(set) => View::Set(set),
            Node::Map(map) => View::Map(map),
            Node::Branch { entries, branches, items } => {
                return Content::Branch { entries, branches, items: items.of(&layer.children) };
            }
            Node::Bucket { items } => return Content::Bucket { items: items.of(&layer.children) },
        };
        Content::Term(view)
    }

    /// What a term is.
    #[inline]
    pub fn view(&self, term: TermId) -> View<'_> {
        match self.content(term) {
            Content::Term(view) => view,
            _ => unreachable!("the parts of a map are never handed out"),
        }
    }

    /// What a term directly holds: its arguments, its items, or its keys and values.
    pub fn parts(&self, term: TermId) -> Vec<TermId> {
        match self.view(term) {
            View::App { args: parts, .. } | View::List { items: parts, .. } => parts.to_vec(),
            View::Set(set) => self.items(set),
            View::Map(map) => {
                self.entries(map).into_iter().flat_map(|(key, value)| [key, value]).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The number of the term with this content, which is added if it is new.
    pub(crate) fn add(&mut self, content: Content) -> TermId {
        let mark = self.mark_of(&content);
        self.find(&content, mark).unwrap_or_else(|| self.add_new(content, mark))
    }

    /// The same for content that isn't there yet.
    fn add_new(&mut self, content: Content, mark: u64) -> TermId {
        let place = number(self.nodes.len());
        let node = self.keep(content);
        self.nodes.push(node);
        self.marks.push(mark);
        let marks = &self.marks;
        self.index.insert_unique(mark, place, |&place| marks[place as usize]);
        TermId(self.first + place)
    }

    fn find(&self, content: &Content, mark: u64) -> Option<TermId> {
        let own_child = content.children().iter().any(|child| child.0 >= self.first);
        if !own_child && let Some(base) = &self.base {
            // Only a term without parts from this layer can be in the base.
            if let Some(term) = base.find(content, mark) {
                return Some(term);
            }
        }
        let same = |&place: &u32| {
            self.marks[place as usize] == mark
                && self.content(TermId(self.first + place)) == *content
        };
        self.index.find(mark, same).map(|&place| TermId(self.first + place))
    }

    /// Copies the content into the side tables.
    fn keep(&mut self, content: Content) -> Node {
        let view = match content {
            Content::Term(view) => view,
            Content::Branch { entries, branches, items } => {
                let items = Span::add(&mut self.children, items);
                return Node::Branch { entries, branches, items };
            }
            Content::Bucket { items } => {
                return Node::Bucket { items: Span::add(&mut self.children, items) };
            }
        };
        match view {
            View::App { symbol, args } => {
                Node::App { symbol, args: Span::add(&mut self.children, args) }
            }
            View::Bool(value) => Node::Bool(value),
            View::Int(Int::Small(value)) => Node::Int(value),
            View::Int(Int::Big(value)) => {
                self.number_bytes += number_bytes(value.bits());
                self.integers.push(value.clone());
                Node::BigInt(number(self.integers.len() - 1))
            }
            View::Bits(Bits { width, value: Word::Small(value) }) => Node::Bits { width, value },
            View::Bits(Bits { width, value: Word::Big(value) }) => {
                self.number_bytes += number_bytes(value.bits());
                self.words.push(value.clone());
                Node::WideBits { width, value: number(self.words.len() - 1) }
            }
            View::String(text) => {
                let start = number(self.text.len());
                self.text.push_str(text);
                Node::String(Span { start, len: number(text.len()) })
            }
            View::Bytes(bytes) => Node::Bytes(Span::add(&mut self.bytes, bytes)),
            View::Token { sort, text } => Node::Token { sort, text },
            View::Unknown { sort, name, width } => Node::Unknown { sort, name, width },
            View::List { sort, items } => {
                Node::List { sort, items: Span::add(&mut self.children, items) }
            }
            View::Set(set) => Node::Set(set),
            View::Map(map) => Node::Map(map),
        }
    }

    fn term(&mut self, view: View) -> TermId {
        self.add(Content::Term(view))
    }

    /// A symbol applied to arguments.
    pub fn app(&mut self, symbol: SymbolId, args: &[TermId]) -> TermId {
        self.term(View::App { symbol, args })
    }

    /// An integer.
    pub fn int(&mut self, value: &BigInt) -> TermId {
        match i64::try_from(value) {
            Ok(value) => self.small_int(value),
            Err(_) => self.term(View::Int(Int::Big(value))),
        }
    }

    /// An integer that fits 64 bits.
    pub fn small_int(&mut self, value: i64) -> TermId {
        self.term(View::Int(Int::Small(value)))
    }

    /// The same, but only if it is there already.
    pub fn find_small_int(&self, value: i64) -> Option<TermId> {
        let content = Content::Term(View::Int(Int::Small(value)));
        self.find(&content, self.mark_of(&content))
    }

    /// A machine integer with the lowest `width` bits of `value`.
    pub fn bits(&mut self, width: u32, value: &BigUint) -> TermId {
        let cut;
        let value = if value.bits() > u64::from(width) {
            cut = value & ((BigUint::from(1u32) << width) - 1u32);
            &cut
        } else {
            value
        };
        let word = u64::try_from(value).map_or(Word::Big(value), Word::Small);
        self.term(View::Bits(Bits { width, value: word }))
    }

    /// A machine integer that holds `value`, modulo 2 to the power of `width`.
    pub fn wrap(&mut self, width: u32, value: &BigInt) -> TermId {
        let cut: BigInt = value & ((BigInt::from(1) << width) - 1i32);
        self.bits(width, cut.magnitude())
    }

    /// Text.
    pub fn string(&mut self, text: &str) -> TermId {
        self.term(View::String(text))
    }

    /// A sequence of bytes.
    pub fn bytes(&mut self, bytes: &[u8]) -> TermId {
        self.term(View::Bytes(bytes))
    }

    /// A word of the language, such as an identifier.
    pub fn token(&mut self, sort: SortId, text: &str) -> TermId {
        let text = self.string(text);
        self.term(View::Token { sort, text })
    }

    /// An unknown value. `width` is the number of bits of a machine integer, and 0 for the rest.
    pub fn unknown(&mut self, sort: SortId, name: &str, width: u32) -> TermId {
        let name = self.string(name);
        self.term(View::Unknown { sort, name, width })
    }

    /// A list.
    // ponytail: a list is one flat node, so adding an item copies it; use a tree if long lists
    // show up in a profile.
    pub fn list(&mut self, sort: SortId, items: &[TermId]) -> TermId {
        self.term(View::List { sort, items })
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

    /// Copies terms from another store on the same base.
    pub fn import(&mut self, from: &Store, roots: &mut [TermId]) {
        self.copy_needed(from, from.first, roots, |store, content, mark| {
            store.find(&content, mark).unwrap_or_else(|| store.add_new(content, mark))
        });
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
            copies.push(add(self, with_children(content, &children), from.mark(term)));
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

    /// Puts terms into an order that depends on their content only.
    pub fn compare(&self, a: TermId, b: TermId) -> Ordering {
        let (mut pending, mut next) = (Vec::new(), Some((a, b)));
        while let Some((a, b)) = next.take().or_else(|| pending.pop()) {
            if a == b {
                continue;
            }
            let (a, b) = (self.content(a), self.content(b));
            let order = compare_heads(&a, &b);
            if order != Ordering::Equal {
                return order;
            }
            let parts = a.children().iter().copied().zip(b.children().iter().copied());
            pending.extend(parts.rev());
        }
        Ordering::Equal
    }
}

/// Content with other parts.
fn with_children<'a>(content: Content<'a>, children: &'a [TermId]) -> Content<'a> {
    match content {
        Content::Term(View::App { symbol, .. }) => {
            Content::Term(View::App { symbol, args: children })
        }
        Content::Term(View::Token { sort, .. }) => {
            Content::Term(View::Token { sort, text: children[0] })
        }
        Content::Term(View::Unknown { sort, width, .. }) => {
            Content::Term(View::Unknown { sort, name: children[0], width })
        }
        Content::Term(View::List { sort, .. }) => {
            Content::Term(View::List { sort, items: children })
        }
        Content::Term(View::Set(set)) if set.size > 0 => {
            Content::Term(View::Set(Collection { root: children[0], ..set }))
        }
        Content::Term(View::Map(map)) if map.size > 0 => {
            Content::Term(View::Map(Collection { root: children[0], ..map }))
        }
        Content::Branch { entries, branches, .. } => {
            Content::Branch { entries, branches, items: children }
        }
        Content::Bucket { .. } => Content::Bucket { items: children },
        without_children => without_children,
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

/// Compares two nodes without looking into their children.
fn compare_heads(a: &Content, b: &Content) -> Ordering {
    use Content::{Branch, Bucket, Term};
    let children = a.children().len().cmp(&b.children().len());
    match (a, b) {
        (Term(View::App { symbol: a, .. }), Term(View::App { symbol: b, .. })) => a.cmp(b),
        (Term(View::Bool(a)), Term(View::Bool(b))) => a.cmp(b),
        (Term(View::Int(Int::Small(a))), Term(View::Int(Int::Small(b)))) => a.cmp(b),
        (Term(View::Int(a)), Term(View::Int(b))) => a.to_big().cmp(&b.to_big()),
        (Term(View::Bits(a)), Term(View::Bits(b))) => {
            a.width.cmp(&b.width).then_with(|| a.unsigned().cmp(&b.unsigned()))
        }
        (Term(View::String(a)), Term(View::String(b))) => a.cmp(b),
        (Term(View::Bytes(a)), Term(View::Bytes(b))) => a.cmp(b),
        (Term(View::Token { sort: a, .. }), Term(View::Token { sort: b, .. })) => a.cmp(b),
        (
            Term(View::Unknown { sort: a, width: v, .. }),
            Term(View::Unknown { sort: b, width: w, .. }),
        ) => (a, v).cmp(&(b, w)),
        (Term(View::List { sort: a, .. }), Term(View::List { sort: b, .. })) => a.cmp(b),
        (Term(View::Set(a)), Term(View::Set(b))) | (Term(View::Map(a)), Term(View::Map(b))) => {
            (a.sort, a.size).cmp(&(b.sort, b.size))
        }
        (Branch { entries: a, branches: v, .. }, Branch { entries: b, branches: w, .. }) => {
            (a, v).cmp(&(b, w))
        }
        (Bucket { .. }, Bucket { .. }) => Ordering::Equal,
        _ => kind(a).cmp(&kind(b)),
    }
    .then(children)
}
