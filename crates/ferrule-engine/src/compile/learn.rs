//! What a rule learns from each decision.

use super::Refusal;
use super::condition::Candidate;
use super::rows::{Check, Entries, Entry, Fact, Row, Source, register_of};
use crate::code::{Register, Shape};
use crate::parts::{Part, collection, name, number, parts, variables};
use ferrule_kore::{CollectionSymbols, Definition, Role, SortKind};
use ferrule_term::{SortId, SymbolId, TermId, View};
use std::rc::Rc;

/// The rules of one tree.
pub(super) struct Rules<'d> {
    pub(super) definition: &'d Definition,
    pub(super) rules: Vec<Candidate<'d>>,
}

/// What a fact does to a check.
enum Effect {
    /// It has to be checked just as before.
    Keep,
    /// It holds, or new checks have taken its place.
    Done,
    /// It can't hold any more, so the rule doesn't fit.
    Fails,
}

/// The pattern of a list, taken apart.
pub(super) struct ListPattern {
    front: Vec<TermId>,
    rest: Option<TermId>,
    back: Vec<TermId>,
}

const TWO_RESTS: &str = "the pattern of a collection may have only one variable for the rest";

impl<'d> Rules<'d> {
    pub(super) fn refuse(&self, row: &Row, message: &str) -> Refusal {
        Refusal { origin: self.rules[row.rule].rule.origin.clone(), message: message.to_owned() }
    }

    pub(super) fn view(&self, term: TermId) -> View<'d> {
        self.definition.store.view(term)
    }

    fn sort_of(&self, term: TermId) -> SortId {
        self.definition.sort_of(&self.definition.store, term)
    }

    /// The symbols of a collection, if this is one of them.
    pub(super) fn collection(&self, symbol: SymbolId) -> Option<CollectionSymbols> {
        collection(self.definition, symbol)
    }

    /// Adds the check that a register fits a pattern, or what follows from it at once. Every term
    /// in that place has the sort `sort`.
    pub(super) fn expect(
        &self,
        row: &mut Row,
        term: Register,
        pattern: TermId,
        sort: SortId,
    ) -> Result<(), Refusal> {
        match self.view(pattern) {
            View::Unknown { sort: wanted, .. } if self.definition.is_subsort(sort, wanted) => {
                return self.find(row, pattern, Source::Register(term));
            }
            View::App { symbol, args } => match self.definition.symbol(symbol).role {
                Role::Both => {
                    self.expect(row, term, args[0], sort)?;
                    return self.expect(row, term, args[1], sort);
                }
                Role::Function => {
                    let Some(symbols) = self.collection(symbol) else {
                        let name = name(self.definition, symbol);
                        return Err(
                            self.refuse(row, &format!("{name} is a function, on a left side"))
                        );
                    };
                    // The right side may use the collection just as it was found.
                    self.find(row, pattern, Source::Register(term))?;
                    if !self.is_list(symbols) {
                        let entries = self.entries(row, term, pattern, symbols)?;
                        return self.expect_entries(row, entries);
                    }
                    self.list_pattern(row, pattern, symbols)?;
                }
                Role::Constructor | Role::Rewritten => {}
            },
            _ => {}
        }
        row.open.push(Check::Pattern(term, pattern));
        Ok(())
    }

    /// Notes where a part of the left side is. A variable that was there before has to be the same.
    fn find(&self, row: &mut Row, part: TermId, source: Source) -> Result<(), Refusal> {
        let Candidate { sorts, needed, .. } = &self.rules[row.rule];
        if let Source::Register(term) = source {
            let conditions = sorts.iter().filter(|condition| condition.variable == part);
            row.open.extend(conditions.map(|it| Check::Sort(term, it.sort, it.belongs)));
        }
        if !needed.contains(&part) {
            return Ok(());
        }
        let earlier = row.found.iter().find(|(known, _)| *known == part);
        match (earlier.map(|(_, source)| source), &source) {
            (None, _) => row.found.push((part, source)),
            (Some(&Source::Register(a)), &Source::Register(b)) => {
                if a != b {
                    row.open.push(Check::Same(a, b, true));
                }
            }
            _ => return Err(self.refuse(row, "the rest of a collection has to be a new variable")),
        }
        Ok(())
    }

    fn is_list(&self, symbols: CollectionSymbols) -> bool {
        let sort = self.definition.symbol(symbols.unit).result;
        matches!(self.definition.sort(sort).kind, SortKind::List(_))
    }

    /// The pattern of a map or a set, taken apart.
    fn entries(
        &self,
        row: &Row,
        map: Register,
        pattern: TermId,
        symbols: CollectionSymbols,
    ) -> Result<Entries, Refusal> {
        let args = &self.definition.symbol(symbols.element).args;
        let sorts = (args[0], args[args.len() - 1]);
        let mut found = Entries { map, entries: Vec::new(), rest: None, taken: Vec::new() };
        for part in parts(&self.definition.store, pattern, symbols) {
            match part {
                Part::Element(key, value) => found.entries.push(Entry { key, value, sorts }),
                Part::Collection(rest) => self.add_rest(row, &mut found.rest, rest)?,
            }
        }
        Ok(found)
    }

    /// The pattern of a list, taken apart.
    pub(super) fn list_pattern(
        &self,
        row: &Row,
        pattern: TermId,
        symbols: CollectionSymbols,
    ) -> Result<ListPattern, Refusal> {
        let mut list = ListPattern { front: Vec::new(), rest: None, back: Vec::new() };
        for part in parts(&self.definition.store, pattern, symbols) {
            match part {
                Part::Element(item, _) if list.rest.is_none() => list.front.push(item),
                Part::Element(item, _) => list.back.push(item),
                Part::Collection(rest) => self.add_rest(row, &mut list.rest, rest)?,
            }
        }
        Ok(list)
    }

    /// Everything in the pattern of a collection that isn't an element has to be one variable.
    fn add_rest(&self, row: &Row, rest: &mut Option<TermId>, part: TermId) -> Result<(), Refusal> {
        if !matches!(self.view(part), View::Unknown { .. }) {
            return Err(self.refuse(row, "this can't be in the pattern of a collection"));
        }
        match rest.replace(part) {
            Some(_) => Err(self.refuse(row, TWO_RESTS)),
            None => Ok(()),
        }
    }

    /// The first entry whose key is known, because all its variables were found.
    pub(super) fn ready(&self, row: &Row, entries: &Entries) -> Option<usize> {
        let found = |variable: &TermId| row.found.iter().any(|(known, _)| known == variable);
        let is_ready = |entry: &Entry| variables(self.definition, entry.key).iter().all(found);
        entries.entries.iter().position(is_ready)
    }

    /// Whether another check may still find a part of the keys that a pattern wants.
    pub(super) fn may_wait(&self, row: &Row, entries: &Entries) -> bool {
        let variables = |term| variables(self.definition, term);
        let missing: Vec<TermId> =
            entries.entries.iter().flat_map(|entry| variables(entry.key)).collect();
        let finds = |term| variables(term).iter().any(|variable| missing.contains(variable));
        row.open.iter().any(|check| match check {
            &Check::Pattern(_, pattern) => finds(pattern),
            Check::Entries(other) if other != entries => {
                let parts = other.entries.iter().flat_map(|entry| [Some(entry.key), entry.value]);
                parts.flatten().any(finds)
            }
            _ => false,
        })
    }

    /// What is left of a row once a fact is known, or nothing if the rule can't fit any more.
    pub(super) fn update(&self, row: &Rc<Row>, fact: Fact) -> Result<Option<Rc<Row>>, Refusal> {
        if !row.open.iter().any(|check| check.is_about(fact)) {
            return Ok(Some(Rc::clone(row)));
        }
        let mut new = Row { rule: row.rule, open: Vec::new(), found: row.found.clone() };
        for check in &row.open {
            let effect = match check {
                _ if !check.is_about(fact) => Effect::Keep,
                &Check::Pattern(term, pattern) => self.on_pattern(&mut new, term, pattern, fact)?,
                Check::Entries(entries) => self.on_entries(&mut new, entries, fact)?,
                &Check::Sort(_, sort, belongs) => self.on_sort_condition(sort, belongs, fact),
                Check::Same(_, _, same) => match fact {
                    Fact::AreSame(_, _, found) if found == *same => Effect::Done,
                    _ => Effect::Fails,
                },
            };
            match effect {
                Effect::Keep => new.open.push(check.clone()),
                Effect::Done => {}
                Effect::Fails => return Ok(None),
            }
        }
        Ok(self.settle_sorts(&mut new, fact).then(|| Rc::new(new)))
    }

    /// Does the same for the conditions about sorts that the fact itself has added to the row. Says
    /// whether the rule can still fit.
    fn settle_sorts(&self, row: &mut Row, fact: Fact) -> bool {
        let mut fits = true;
        row.open.retain(|check| match *check {
            Check::Sort(_, sort, belongs) if check.is_about(fact) => {
                let effect = self.on_sort_condition(sort, belongs, fact);
                fits &= !matches!(effect, Effect::Fails);
                matches!(effect, Effect::Keep)
            }
            _ => true,
        });
        fits
    }

    /// Whether the term that a fact is about belongs to a sort, if the fact settles that.
    fn belongs(&self, sort: SortId, fact: Fact) -> Option<bool> {
        match fact {
            Fact::IsSymbol(_, symbol, _) => {
                let result = self.definition.symbol(symbol).result;
                Some(self.definition.is_subsort(result, sort))
            }
            Fact::IsValue(_, value) => Some(self.definition.is_subsort(self.sort_of(value), sort)),
            Fact::HasSort(_, known, true) if self.definition.is_subsort(known, sort) => Some(true),
            Fact::HasSort(_, known, false) if self.definition.is_subsort(sort, known) => {
                Some(false)
            }
            _ => None,
        }
    }

    fn on_sort_condition(&self, sort: SortId, wanted: bool, fact: Fact) -> Effect {
        match self.belongs(sort, fact) {
            Some(belongs) if belongs == wanted => Effect::Done,
            Some(_) => Effect::Fails,
            None => Effect::Keep,
        }
    }

    fn on_pattern(
        &self,
        row: &mut Row,
        term: Register,
        pattern: TermId,
        fact: Fact,
    ) -> Result<Effect, Refusal> {
        match self.view(pattern) {
            // The pattern is a variable, and only its sort is open.
            View::Unknown { sort, .. } => {
                let effect = self.on_sort_condition(sort, true, fact);
                if let Effect::Done = effect {
                    self.find(row, pattern, Source::Register(term))?;
                }
                Ok(effect)
            }
            View::App { symbol, args } => match self.collection(symbol) {
                Some(symbols) => self.on_list(row, term, (pattern, symbols), fact),
                None => self.on_symbol(row, (term, pattern), (symbol, args), fact),
            },
            _ => Ok(self.on_value(pattern, fact)),
        }
    }

    fn on_symbol(
        &self,
        row: &mut Row,
        (term, pattern): (Register, TermId),
        (symbol, args): (SymbolId, &[TermId]),
        fact: Fact,
    ) -> Result<Effect, Refusal> {
        let declared = self.definition.symbol(symbol);
        Ok(match fact {
            Fact::IsSymbol(_, found, to)
                if found == symbol || declared.overloads.contains(&found) =>
            {
                self.find(row, pattern, Source::Register(term))?;
                let sorts = &self.definition.symbol(found).args;
                for ((to, &arg), &sort) in (to..).zip(args).zip(sorts) {
                    self.expect(row, to, arg, sort)?;
                }
                Effect::Done
            }
            Fact::IsSymbol(..) | Fact::IsValue(..) | Fact::HasItems(..) => Effect::Fails,
            Fact::IsNoneOf(_, symbols) if symbols.contains(&symbol) => Effect::Fails,
            Fact::HasSort(_, known, has) => {
                let smaller = declared.overloads.iter();
                let smaller = smaller.map(|&symbol| self.definition.symbol(symbol).result);
                self.on_sort(smaller.chain([declared.result]), known, has)
            }
            _ => Effect::Keep,
        })
    }

    fn on_value(&self, pattern: TermId, fact: Fact) -> Effect {
        match fact {
            Fact::IsValue(_, value) if value == pattern => Effect::Done,
            Fact::IsSymbol(..) | Fact::IsValue(..) => Effect::Fails,
            Fact::IsNoValueOf(_, values) if values.contains(&pattern) => Effect::Fails,
            Fact::HasSort(_, known, has) => self.on_sort([self.sort_of(pattern)], known, has),
            Fact::HasItems(..) if !matches!(self.view(pattern), View::List { .. }) => Effect::Fails,
            _ => Effect::Keep,
        }
    }

    fn on_list(
        &self,
        row: &mut Row,
        term: Register,
        (pattern, symbols): (TermId, CollectionSymbols),
        fact: Fact,
    ) -> Result<Effect, Refusal> {
        let list = self.list_pattern(row, pattern, symbols)?;
        let element = self.definition.symbol(symbols.element);
        Ok(match fact {
            Fact::HasItems(_, shape, to) if shape == list.shape() => {
                if let Some(rest) = list.rest {
                    self.find(row, rest, Source::Middle(term, shape))?;
                }
                for (to, &item) in (to..).zip(list.front.iter().chain(&list.back)) {
                    self.expect(row, to, item, element.args[0])?;
                }
                Effect::Done
            }
            Fact::LacksItems(_, shape) if shape == list.shape() => Effect::Fails,
            Fact::IsSymbol(..) => Effect::Fails,
            Fact::IsValue(_, value) if !matches!(self.view(value), View::List { .. }) => {
                Effect::Fails
            }
            Fact::HasSort(_, known, has) => self.on_sort([element.result], known, has),
            _ => Effect::Keep,
        })
    }

    /// The term is or isn't of the sort `known`. What fits the pattern has one of `sorts`.
    fn on_sort(&self, sorts: impl IntoIterator<Item = SortId>, known: SortId, has: bool) -> Effect {
        let mut sorts = sorts.into_iter();
        let fits = sorts.any(|sort| self.definition.is_subsort(sort, known) == has);
        if fits { Effect::Keep } else { Effect::Fails }
    }

    fn on_entries(&self, row: &mut Row, entries: &Entries, fact: Fact) -> Result<Effect, Refusal> {
        let is_key = |entry: &Entry, key| register_of(row, entry.key) == Some(key);
        let place_of = |key| entries.entries.iter().position(|entry| is_key(entry, key));
        let wanted = number(entries.entries.len() + entries.taken.len());
        Ok(match (fact, entries.rest) {
            (Fact::HasKey(_, key, value), _) => match place_of(key) {
                Some(place) => {
                    self.take(row, entries, place, (key, value))?;
                    Effect::Done
                }
                None => Effect::Keep,
            },
            (Fact::LacksKey(_, key), _) if place_of(key).is_some() => Effect::Fails,
            (Fact::HasSize(_, size, true), Some(_)) if size < wanted => Effect::Fails,
            (Fact::HasSize(_, size, true), None) if size != wanted => Effect::Fails,
            (Fact::HasSize(_, _, true), None) if entries.entries.is_empty() => Effect::Done,
            (Fact::HasSize(_, size, false), None) if size == wanted => Effect::Fails,
            _ => Effect::Keep,
        })
    }

    /// Uses up one entry of a pattern, now that the registers of its key and its value are known.
    pub(super) fn take(
        &self,
        row: &mut Row,
        entries: &Entries,
        place: usize,
        (key, value): (Register, Register),
    ) -> Result<(), Refusal> {
        let mut left = entries.clone();
        let entry = left.entries.remove(place);
        // Two entries of a pattern are two entries of the map.
        row.open.extend(left.taken.iter().map(|&other| Check::Same(other, key, false)));
        left.taken.push(key);
        self.expect(row, key, entry.key, entry.sorts.0)?;
        if let Some(pattern) = entry.value {
            self.expect(row, value, pattern, entry.sorts.1)?;
        }
        self.expect_entries(row, left)
    }

    /// Adds the check for what is still open of a map or a set. Without entries, all that is left
    /// belongs to the variable for the rest.
    fn expect_entries(&self, row: &mut Row, open: Entries) -> Result<(), Refusal> {
        match open.rest {
            Some(rest) if open.entries.is_empty() => {
                self.find(row, rest, Source::Without(open.map, open.taken))
            }
            _ => {
                row.open.push(Check::Entries(open));
                Ok(())
            }
        }
    }
}

impl ListPattern {
    pub(super) fn shape(&self) -> Shape {
        let length = |items: &[TermId]| u16::try_from(items.len()).expect("a pattern is short");
        Shape { front: length(&self.front), back: length(&self.back), exact: self.rest.is_none() }
    }
}
