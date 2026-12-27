//! Applies the rules for macros, which happens before anything runs.

use crate::language::{Language, Order, SymbolId};
use crate::rule::Rule;
use crate::term::{Side, Term};
use std::collections::HashMap;
use std::sync::Arc;

/// What a macro turns into.
struct Expansion {
    left: Term,
    right: Term,
}

pub(crate) struct Macros {
    expansions: HashMap<SymbolId, Vec<Expansion>>,
}

type Found = HashMap<Arc<str>, Term>;

impl Macros {
    pub(crate) fn new(rules: Vec<Rule>) -> Result<Macros, (crate::source::Place, String)> {
        let mut expansions: HashMap<SymbolId, Vec<(i32, Expansion)>> = HashMap::new();
        for rule in rules {
            let left = rule.body.clone().side(Side::Left);
            let right = rule.body.side(Side::Right);
            let Term::Apply(symbol, _, _) = &left else {
                return Err((rule.place, "a macro has to start with an operation".to_owned()));
            };
            if rule.requires.is_some() || rule.ensures.is_some() {
                return Err((rule.place, "a macro with a condition isn't supported".to_owned()));
            }
            let priority = rule.priority.unwrap_or(if rule.owise { 200 } else { 50 });
            expansions.entry(*symbol).or_default().push((priority, Expansion { left, right }));
        }
        let sorted = expansions.into_iter().map(|(symbol, mut list)| {
            list.sort_by_key(|(priority, _)| *priority);
            (symbol, list.into_iter().map(|(_, expansion)| expansion).collect())
        });
        Ok(Macros { expansions: sorted.collect() })
    }

    /// Replaces every macro in a term. What a macro turns into can hold others, but not itself.
    pub(crate) fn expand(&self, language: &Language, order: &Order, term: Term) -> Term {
        if self.expansions.is_empty() {
            return term;
        }
        self.expand_except(language, order, term, &mut Vec::new())
    }

    fn expand_except(
        &self,
        language: &Language,
        order: &Order,
        term: Term,
        open: &mut Vec<SymbolId>,
    ) -> Term {
        stacker::maybe_grow(64 << 10, 4 << 20, || {
            let term = term.map(&mut |part| self.expand_except(language, order, part, open)).flat();
            let Term::Apply(symbol, _, _) = term else { return term };
            if open.contains(&symbol) {
                return term;
            }
            let Some(right) = self.expand_top(language, order, symbol, &term) else { return term };
            open.push(symbol);
            let right = self.expand_except(language, order, right, open);
            open.pop();
            right
        })
    }

    /// What the first macro that fits makes out of the term itself.
    fn expand_top(
        &self,
        language: &Language,
        order: &Order,
        symbol: SymbolId,
        term: &Term,
    ) -> Option<Term> {
        self.expansions.get(&symbol)?.iter().find_map(|Expansion { left, right }| {
            let mut found = Found::new();
            matches(language, order, left, term, &mut found)
                .then(|| right.clone().replace(&|name, _| found.get(name).cloned()))
        })
    }
}

/// Whether a term has the shape of the pattern, and what its variables stand for.
fn matches(
    language: &Language,
    order: &Order,
    pattern: &Term,
    term: &Term,
    found: &mut Found,
) -> bool {
    match (pattern, term) {
        (Term::Variable(name, sort), _) => {
            order.is_below(term.sort(language), *sort)
                && found.entry(name.clone()).or_insert_with(|| term.clone()) == term
        }
        (Term::Apply(a, _, inside), Term::Apply(b, _, parts)) => {
            a == b
                && inside.len() == parts.len()
                && inside.iter().zip(parts).all(|(a, b)| matches(language, order, a, b, found))
        }
        _ => pattern == term,
    }
}
