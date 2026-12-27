//! What is known about each rule while a decision tree is compiled.
//!
//! A row stands for a rule that may still fit. It lists the checks that are still open, and where
//! the parts of the left side were found. After each decision, [`Rules::update`] works out what a
//! row learns from it.

use crate::code::{Register, Shape};
use crate::compile::{Part, Refusal, list_symbols, name, parts};
use crate::condition::Candidate;
use ferrule_kore::{CollectionSymbols, Definition, Role};
use ferrule_term::{SortId, SymbolId, TermId, View};
use std::collections::BTreeSet;
use std::rc::Rc;

/// Where a part of the left side is once a rule fits.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum Source {
    Register(Register),
    /// What a pattern left of a list.
    Middle(Register, Shape),
}

/// The parts of a left side that were found, variables above all.
pub(crate) type Found = Vec<(TermId, Source)>;

/// A rule that may still fit.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Row {
    /// Its place among the rules of the tree.
    pub(crate) rule: usize,
    pub(crate) open: Vec<Check>,
    pub(crate) found: Found,
}

/// Something that still has to hold.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum Check {
    /// The term in a register fits a pattern.
    Pattern(Register, TermId),
    /// The term in a register belongs to a sort, or doesn't. A side condition asks for that.
    Sort(Register, SortId, bool),
    /// Two registers hold the same term, or two different ones.
    Same(Register, Register, bool),
}

/// What a decision found out about the term in a register, which always comes first.
#[derive(Clone, Copy)]
pub(crate) enum Fact<'t> {
    /// The arguments of the symbol are in the registers from the last one on.
    IsSymbol(Register, SymbolId, Register),
    IsNoneOf(Register, &'t BTreeSet<SymbolId>),
    IsValue(Register, TermId),
    IsNoValueOf(Register, &'t BTreeSet<TermId>),
    HasSort(Register, SortId, bool),
    /// The items are in the registers from the last one on.
    HasItems(Register, Shape, Register),
    LacksItems(Register, Shape),
    AreSame(Register, Register, bool),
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
pub(crate) struct ListPattern {
    front: Vec<TermId>,
    rest: Option<TermId>,
    back: Vec<TermId>,
}

const TWO_RESTS: &str = "the pattern of a list may have only one variable for the rest";

/// The rules of one tree.
pub(crate) struct Rules<'d> {
    pub(crate) definition: &'d Definition,
    pub(crate) rules: Vec<Candidate<'d>>,
}

impl<'d> Rules<'d> {
    pub(crate) fn refuse(&self, row: &Row, message: &str) -> Refusal {
        Refusal { origin: self.rules[row.rule].rule.origin.clone(), message: message.to_owned() }
    }

    pub(crate) fn view(&self, term: TermId) -> View<'d> {
        self.definition.store.view(term)
    }

    fn sort_of(&self, term: TermId) -> SortId {
        self.definition.sort_of(&self.definition.store, term)
    }

    /// The symbols that lists are written with, if this is one of them.
    pub(crate) fn list_symbols(&self, symbol: SymbolId) -> Option<CollectionSymbols> {
        list_symbols(self.definition, symbol)
    }

    /// Adds the check that a register fits a pattern, or what follows from it at once. Every term
    /// in that place has the sort `sort`.
    pub(crate) fn expect(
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
                    let Some(symbols) = self.list_symbols(symbol) else {
                        let name = name(self.definition, symbol);
                        return Err(
                            self.refuse(row, &format!("{name} is a function, on a left side"))
                        );
                    };
                    // The right side may use the list just as it was found.
                    self.find(row, pattern, Source::Register(term))?;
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
            _ => return Err(self.refuse(row, "the rest of a list has to be a new variable")),
        }
        Ok(())
    }

    /// The pattern of a list, taken apart.
    pub(crate) fn list_pattern(
        &self,
        row: &Row,
        pattern: TermId,
        symbols: CollectionSymbols,
    ) -> Result<ListPattern, Refusal> {
        let mut list = ListPattern { front: Vec::new(), rest: None, back: Vec::new() };
        for part in parts(&self.definition.store, pattern, symbols) {
            match part {
                Part::Item(item) if list.rest.is_none() => list.front.push(item),
                Part::Item(item) => list.back.push(item),
                Part::List(rest) => self.add_rest(row, &mut list.rest, rest)?,
            }
        }
        Ok(list)
    }

    /// Everything in the pattern of a list that isn't an item has to be one variable.
    fn add_rest(&self, row: &Row, rest: &mut Option<TermId>, part: TermId) -> Result<(), Refusal> {
        if !matches!(self.view(part), View::Unknown { .. }) {
            return Err(self.refuse(row, "this can't be in the pattern of a list"));
        }
        match rest.replace(part) {
            Some(_) => Err(self.refuse(row, TWO_RESTS)),
            None => Ok(()),
        }
    }

    /// What is left of a row once a fact is known, or nothing if the rule can't fit any more.
    pub(crate) fn update(&self, row: &Rc<Row>, fact: Fact) -> Result<Option<Rc<Row>>, Refusal> {
        if !row.open.iter().any(|check| check.is_about(fact)) {
            return Ok(Some(Rc::clone(row)));
        }
        let mut new = Row { rule: row.rule, open: Vec::new(), found: row.found.clone() };
        for check in &row.open {
            let effect = match check {
                _ if !check.is_about(fact) => Effect::Keep,
                &Check::Pattern(term, pattern) => self.on_pattern(&mut new, term, pattern, fact)?,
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
        // The fact may have added such a condition, and settle it as well.
        let mut fails = false;
        new.open.retain(|check| {
            let &Check::Sort(_, sort, belongs) = check else { return true };
            let effect = if check.is_about(fact) {
                self.on_sort_condition(sort, belongs, fact)
            } else {
                Effect::Keep
            };
            fails |= matches!(effect, Effect::Fails);
            matches!(effect, Effect::Keep)
        });
        Ok(if fails { None } else { Some(Rc::new(new)) })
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
            View::App { symbol, args } => match self.list_symbols(symbol) {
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
}

impl Row {
    /// How many registers there are up to the last one that this row still needs.
    pub(crate) fn registers(&self) -> u32 {
        let open = self.open.iter().map(|check| match check {
            Check::Pattern(term, _) | Check::Sort(term, ..) => *term,
            Check::Same(a, b, _) => *a.max(b),
        });
        let found = self.found.iter().map(|(_, source)| match source {
            Source::Register(register) | Source::Middle(register, _) => *register,
        });
        open.chain(found).map(|register| register + 1).max().unwrap_or(0)
    }
}

impl Check {
    /// Whether one decision tells something about both checks.
    pub(crate) fn is_like(&self, other: &Check) -> bool {
        match (self, other) {
            (
                Check::Pattern(a, _) | Check::Sort(a, ..),
                Check::Pattern(b, _) | Check::Sort(b, ..),
            ) => a == b,
            (Check::Same(a, b, _), Check::Same(c, d, _)) => (a, b) == (c, d),
            _ => false,
        }
    }

    /// Whether a fact can change this check.
    fn is_about(&self, fact: Fact) -> bool {
        match (self, fact) {
            (
                Check::Pattern(term, _) | Check::Sort(term, ..),
                Fact::IsSymbol(place, ..)
                | Fact::IsNoneOf(place, _)
                | Fact::IsValue(place, _)
                | Fact::IsNoValueOf(place, _)
                | Fact::HasSort(place, ..)
                | Fact::HasItems(place, ..)
                | Fact::LacksItems(place, _),
            ) => *term == place,
            (Check::Same(a, b, _), Fact::AreSame(c, d, _)) => (*a, *b) == (c, d),
            _ => false,
        }
    }
}

impl ListPattern {
    pub(crate) fn shape(&self) -> Shape {
        let length = |items: &[TermId]| u16::try_from(items.len()).expect("a pattern is short");
        Shape { front: length(&self.front), back: length(&self.back), exact: self.rest.is_none() }
    }
}
