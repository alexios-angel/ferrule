//! Earley's algorithm. It parses with any grammar, ambiguous ones included, and finds every way to
//! read a text.

use crate::grammar::{FormId, Grammar, Slot, Step, Yields};
use crate::scanner::Token;
use std::collections::HashMap;

/// An item: a form of which the parts before the dot have been read. If the dot is at the end, it
/// is a node of the syntax tree.
pub(crate) struct Item {
    pub(crate) form: FormId,
    pub(crate) dot: usize,
    /// The number of the token where it starts.
    pub(crate) start: usize,
    /// Every way to get here: the item with the dot one part further left, and the node that fills
    /// the part, unless a token does.
    pub(crate) ways: Vec<Way>,
}

pub(crate) type Way = (ItemId, Option<ItemId>);

/// The number of the token before which an item ends, and its place among those.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) struct ItemId {
    pub(crate) end: usize,
    pub(crate) index: usize,
}

#[derive(Default)]
struct Set {
    items: Vec<Item>,
    known: HashMap<(FormId, usize, usize), usize>,
    /// The items that wait for a node, by what they wait for.
    waiting: Vec<(Slot, Vec<usize>)>,
    /// The nodes without any token.
    empty: Vec<(Yields, usize)>,
}

/// Every way to read a text.
pub(crate) struct Chart {
    sets: Vec<Set>,
    /// The nodes that cover the whole text.
    pub(crate) roots: Vec<ItemId>,
}

impl Chart {
    pub(crate) fn item(&self, id: ItemId) -> &Item {
        &self.sets[id.end].items[id.index]
    }
}

/// Reads the tokens as what the slot wants. If that fails, it gives the number of the token where
/// it is stuck.
pub(crate) fn parse(
    grammar: &Grammar,
    text: &str,
    tokens: &[Token],
    wanted: Slot,
) -> Result<Chart, usize> {
    let mut parser = Parser { grammar, text, tokens, sets: vec![Set::default()], at: 0 };
    parser.predict(wanted);
    parser.finish_set();
    for at in 0..tokens.len() {
        parser.sets.push(Set::default());
        parser.at = at + 1;
        if !parser.read_token(at) {
            return Err(at);
        }
        parser.finish_set();
    }
    let roots = parser.roots(wanted);
    if roots.is_empty() { Err(tokens.len()) } else { Ok(Chart { sets: parser.sets, roots }) }
}

struct Parser<'p> {
    grammar: &'p Grammar,
    text: &'p str,
    tokens: &'p [Token],
    sets: Vec<Set>,
    /// The set that is being filled.
    at: usize,
}

impl Parser<'_> {
    /// What a finished item is. A cast names its sort in its last token.
    fn yields(&self, item: &Item) -> Yields {
        match self.grammar.form(item.form).yields {
            Yields::Cast => {
                // The token ends where the item does, and the set knows that place.
                let last = self.tokens[self.at - 1];
                self.grammar
                    .cast_sort(&self.text[last.start..last.end])
                    .map_or(Yields::Free, Yields::Sort)
            }
            yields => yields,
        }
    }

    /// The nodes that cover the whole text.
    fn roots(&self, wanted: Slot) -> Vec<ItemId> {
        let is_root = |item: &Item| {
            let form = self.grammar.form(item.form);
            item.start == 0
                && item.dot == form.steps.len()
                && self.grammar.accepts(wanted, self.yields(item))
        };
        let items = self.sets[self.at].items.iter().enumerate();
        let roots = items.filter(|(_, item)| is_root(item));
        roots.map(|(index, _)| ItemId { end: self.at, index }).collect()
    }

    /// Adds an item to the current set, or one more way to get to it.
    fn add(&mut self, form: FormId, dot: usize, start: usize, way: Option<Way>) {
        let set = &mut self.sets[self.at];
        let index = *set.known.entry((form, dot, start)).or_insert_with(|| {
            set.items.push(Item { form, dot, start, ways: Vec::new() });
            set.items.len() - 1
        });
        let ways = &mut set.items[index].ways;
        if let Some(way) = way
            && !ways.contains(&way)
        {
            ways.push(way);
        }
    }

    /// Starts every form that could fill the slot and can begin with the next token.
    fn predict(&mut self, slot: Slot) {
        let next = self.tokens.get(self.at).map(|token| token.kind);
        for form in self.grammar.starts(slot, next) {
            self.add(form, 0, self.at, None);
        }
    }

    /// Moves every item past the token, if that is what it wants next.
    fn read_token(&mut self, at: usize) -> bool {
        let kind = self.tokens[at].kind;
        for index in 0..self.sets[at].items.len() {
            let Item { form, dot, start, .. } = self.sets[at].items[index];
            if self.grammar.form(form).steps.get(dot) == Some(&Step::Token(kind)) {
                self.add(form, dot + 1, start, Some((ItemId { end: at, index }, None)));
            }
        }
        !self.sets[self.at].items.is_empty()
    }

    /// Follows every item of the current set until nothing new comes up.
    fn finish_set(&mut self) {
        let mut index = 0;
        while index < self.sets[self.at].items.len() {
            let Item { form, dot, .. } = self.sets[self.at].items[index];
            match self.grammar.form(form).steps.get(dot) {
                None => self.complete(index),
                Some(&Step::Slot(slot)) => self.wait(index, slot),
                Some(Step::Token(_)) => {}
            }
            index += 1;
        }
    }

    fn wait(&mut self, index: usize, slot: Slot) {
        let waiting = &mut self.sets[self.at].waiting;
        if let Some((_, items)) = waiting.iter_mut().find(|(wanted, _)| *wanted == slot) {
            items.push(index);
        } else {
            waiting.push((slot, vec![index]));
            self.predict(slot);
        }
        // A node without tokens may have been finished before this item came.
        for (yields, node) in self.sets[self.at].empty.clone() {
            if self.grammar.accepts(slot, yields) {
                self.advance(ItemId { end: self.at, index }, node);
            }
        }
    }

    fn complete(&mut self, index: usize) {
        let item = &self.sets[self.at].items[index];
        let (start, yields) = (item.start, self.yields(item));
        if start == self.at {
            self.sets[self.at].empty.push((yields, index));
        }
        let waiting = self.sets[start].waiting.iter();
        let ready = waiting.filter(|(slot, _)| self.grammar.accepts(*slot, yields));
        let ready: Vec<usize> = ready.flat_map(|(_, items)| items).copied().collect();
        for parent in ready {
            self.advance(ItemId { end: start, index: parent }, index);
        }
    }

    /// Moves the dot of an item past a node, unless the priorities forbid that.
    fn advance(&mut self, parent: ItemId, node: usize) {
        let Item { form, dot, start, .. } = self.sets[parent.end].items[parent.index];
        let child = self.sets[self.at].items[node].form;
        if self.grammar.may_hold(form, dot, child) {
            let node = ItemId { end: self.at, index: node };
            self.add(form, dot + 1, start, Some((parent, Some(node))));
        }
    }
}
