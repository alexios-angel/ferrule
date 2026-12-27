//! A matcher that is slow and simple: it tries every way in which a pattern could fit.

use crate::random::{Builder, symbol};
use ferrule_engine::{Engine, Limits, Stop};
use ferrule_kore::{Role, Rule};
use ferrule_term::{SortId, Store, SymbolId, TermId, View};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// Every question here is a small one.
pub const LIMITS: Limits = Limits { steps: 10_000, time: Duration::MAX, memory: 64 << 20 };

/// What each variable stands for.
pub type Bindings = HashMap<TermId, TermId>;

pub fn variables(store: &Store, term: TermId, found: &mut HashSet<TermId>) {
    match store.view(term) {
        View::Unknown { .. } => {
            found.insert(term);
        }
        View::App { args: parts, .. } | View::List { items: parts, .. } => {
            parts.iter().for_each(|&part| variables(store, part, found));
        }
        View::Map(entries) | View::Set(entries) => {
            for (key, value) in store.entries(entries) {
                variables(store, key, found);
                variables(store, value, found);
            }
        }
        _ => {}
    }
}

/// A part of a collection, or of the pattern of one.
#[derive(Clone, Debug)]
enum Piece {
    Element(Vec<TermId>),
    Rest(TermId),
}

fn flat(store: &Store, pattern: TermId) -> Vec<Piece> {
    let is_one_of = |it: SymbolId, names: [&str; 3]| names.iter().any(|name| symbol(name) == it);
    match store.view(pattern) {
        View::App { symbol, args } if is_one_of(symbol, ["maps", "sets", "lists"]) => {
            args.iter().flat_map(|&arg| flat(store, arg)).collect()
        }
        View::App { symbol, .. } if is_one_of(symbol, ["noMap", "noSet", "noList"]) => Vec::new(),
        View::App { args, .. } => vec![Piece::Element(args.to_vec())],
        View::List { items, .. } => items.iter().map(|&item| Piece::Element(vec![item])).collect(),
        View::Set(set) => store.items(set).iter().map(|&item| Piece::Element(vec![item])).collect(),
        View::Map(map) => {
            let entries = store.entries(map);
            entries.iter().map(|&(key, value)| Piece::Element(vec![key, value])).collect()
        }
        _ => vec![Piece::Rest(pattern)],
    }
}

/// The plain matcher.
pub struct Plain<'s> {
    pub engine: &'s Engine,
    pub store: &'s mut Store,
}

impl Plain<'_> {
    /// Every configuration that one step leads to. `None` stands for a step that isn't defined.
    pub fn steps(&mut self, start: TermId) -> HashSet<Option<TermId>> {
        let mut rules: Vec<&Rule> = self.engine.definition().rules.iter().collect();
        rules.sort_by_key(|rule| rule.priority);
        for equal in rules.chunk_by(|a, b| a.priority == b.priority) {
            let found: HashSet<Option<TermId>> =
                equal.iter().flat_map(|rule| self.apply(rule, start)).collect();
            if !found.is_empty() {
                return found;
            }
        }
        HashSet::new()
    }

    /// Everything that one rule makes of a configuration.
    fn apply(&mut self, rule: &Rule, start: TermId) -> Vec<Option<TermId>> {
        let mut found = Vec::new();
        for bindings in self.fits(rule.left, start, vec![Bindings::new()]) {
            if self.value(rule.requires, &bindings) == Some(TermId::TRUE) {
                found.push(self.value(rule.right, &bindings));
            }
        }
        found
    }

    /// The value of a term with these variables, or nothing if it isn't defined.
    pub fn value(&mut self, term: TermId, bindings: &Bindings) -> Option<TermId> {
        let term = self.replace(term, bindings);
        match self.engine.evaluate(self.store, term, LIMITS, &mut || false) {
            Ok(value) => Some(value),
            Err(Stop::Undefined(_)) => None,
            Err(stop) => panic!("{}", stop.explain(self.engine.definition(), self.store)),
        }
    }

    /// Every way in which `term` fits `pattern`, going on from each of the ways in `from`.
    fn fits(&mut self, pattern: TermId, term: TermId, from: Vec<Bindings>) -> Vec<Bindings> {
        if from.is_empty() {
            return from;
        }
        let (symbol, args) = match self.store.view(pattern) {
            View::Unknown { sort, .. } => return self.bind((pattern, sort), term, from),
            View::App { symbol, args } => (self.engine.definition().symbol(symbol), args.to_vec()),
            _ if pattern == term => return from,
            _ => return Vec::new(),
        };
        if symbol.role == Role::Both {
            let first = self.fits(args[0], term, from);
            return self.fits(args[1], term, first);
        }
        let own = self.store.view(pattern);
        match self.store.view(term) {
            View::App { symbol: it, args: parts }
                if matches!(own, View::App { symbol, .. } if symbol == it)
                    || symbol.overloads.contains(&it) =>
            {
                let pairs = args.into_iter().zip(parts.to_vec());
                pairs.fold(from, |from, (pattern, part)| self.fits(pattern, part, from))
            }
            View::List { items, .. } => {
                let items = items.to_vec();
                self.list_fits(&flat(self.store, pattern), &items, from)
            }
            View::Map(_) | View::Set(_) => self.entries_fit(&flat(self.store, pattern), term, from),
            _ => Vec::new(),
        }
    }

    /// The ways in which a variable of a sort can stand for `term`.
    fn bind(
        &self,
        (variable, wanted): (TermId, SortId),
        term: TermId,
        mut from: Vec<Bindings>,
    ) -> Vec<Bindings> {
        let definition = self.engine.definition();
        if !definition.is_subsort(definition.sort_of(self.store, term), wanted) {
            return Vec::new();
        }
        from.retain_mut(|bindings| *bindings.entry(variable).or_insert(term) == term);
        from
    }

    fn list_fits(
        &mut self,
        parts: &[Piece],
        items: &[TermId],
        from: Vec<Bindings>,
    ) -> Vec<Bindings> {
        match (parts, items) {
            ([], []) => from,
            ([Piece::Rest(rest), others @ ..], _) => {
                let sort = self.engine.definition().sort_of(self.store, *rest);
                let fits = |length| {
                    let list = self.store.list(sort, &items[..length]);
                    let from = self.fits(*rest, list, from.clone());
                    self.list_fits(others, &items[length..], from)
                };
                (0..=items.len()).flat_map(fits).collect()
            }
            ([Piece::Element(pattern), others @ ..], [first, items @ ..]) => {
                let from = self.fits(pattern[0], *first, from);
                self.list_fits(others, items, from)
            }
            _ => Vec::new(),
        }
    }

    fn entries_fit(&mut self, parts: &[Piece], all: TermId, from: Vec<Bindings>) -> Vec<Bindings> {
        let entries: Vec<(TermId, TermId)> = match self.store.view(all) {
            View::Map(map) | View::Set(map) => self.store.entries(map),
            _ => unreachable!("it stays a collection"),
        };
        match parts {
            [] if entries.is_empty() => from,
            [] => Vec::new(),
            [Piece::Rest(rest)] => self.fits(*rest, all, from),
            // The rest is what the other parts leave, so it comes last.
            [Piece::Rest(rest), others @ ..] => {
                let parts = [others, &[Piece::Rest(*rest)]].concat();
                self.entries_fit(&parts, all, from)
            }
            [Piece::Element(pattern), others @ ..] => {
                let fits = |(key, value)| {
                    let from = self.entry_fits(pattern, [key, value], from.clone());
                    let left = self.without(all, key);
                    self.entries_fit(others, left, from)
                };
                entries.into_iter().flat_map(fits).collect()
            }
        }
    }

    /// The pattern of an item of a set has one part, and the one of an entry of a map has two.
    fn entry_fits(
        &mut self,
        pattern: &[TermId],
        entry: [TermId; 2],
        from: Vec<Bindings>,
    ) -> Vec<Bindings> {
        let pairs = pattern.iter().zip(entry);
        pairs.fold(from, |from, (&pattern, part)| self.fits(pattern, part, from))
    }

    fn without(&mut self, all: TermId, key: TermId) -> TermId {
        match self.store.view(all) {
            View::Map(map) => self.store.remove_entry(map, key),
            View::Set(set) => self.store.remove_item(set, key),
            _ => unreachable!("it stays a collection"),
        }
    }

    pub fn replace(&mut self, term: TermId, bindings: &Bindings) -> TermId {
        match self.store.view(term) {
            View::Unknown { .. } => bindings[&term],
            View::App { symbol, args } => {
                let args = args.to_vec();
                let args = self.replace_all(&args, bindings);
                self.store.app(symbol, &args)
            }
            _ if !self.store.has_unknowns(term) => term,
            View::List { .. } => self.rebuild(term, bindings, ["noList", "lists", "item"]),
            View::Set(_) => self.rebuild(term, bindings, ["noSet", "sets", "member"]),
            View::Map(_) => self.rebuild(term, bindings, ["noMap", "maps", "entry"]),
            _ => unreachable!("nothing else has unknowns inside"),
        }
    }

    fn replace_all(&mut self, terms: &[TermId], bindings: &Bindings) -> Vec<TermId> {
        terms.iter().map(|&term| self.replace(term, bindings)).collect()
    }

    /// Puts a collection together again from its parts, because two keys may become the same one.
    fn rebuild(
        &mut self,
        term: TermId,
        bindings: &Bindings,
        [unit, concat, element]: [&str; 3],
    ) -> TermId {
        let mut elements = Vec::new();
        for piece in flat(self.store, term) {
            let Piece::Element(parts) = piece else { unreachable!("it isn't a pattern") };
            let parts = self.replace_all(&parts, bindings);
            elements.push(self.store.app(symbol(element), &parts));
        }
        Builder { store: self.store, allowed: None }.join(unit, concat, &elements)
    }
}
