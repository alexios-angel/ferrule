//! Builds terms once the sorts of the variables are known.

use super::{Sorts, Typed, Typer, is_variable};
use crate::grammar::arguments;
use crate::language::{ProductionId, SortId};
use crate::term::Term;
use crate::tree::{NodeKind, NodeRef};

/// Builds terms once the sorts of the variables are known.
pub(super) struct Builder<'b> {
    pub(super) typer: &'b Typer<'b>,
    pub(super) sorts: &'b Sorts,
}

impl Builder<'_> {
    pub(super) fn whole(&self, node: &NodeRef, expected: Option<SortId>) -> Typed {
        let NodeKind::Rule(body, requires, ensures) = &node.kind else {
            return Typed { body: self.term(node, expected), requires: None, ensures: None };
        };
        let condition = |condition: &Option<NodeRef>| {
            condition.as_ref().map(|condition| self.term(condition, Some(SortId::BOOL)))
        };
        Typed {
            body: self.term(body, expected),
            requires: condition(requires),
            ensures: condition(ensures),
        }
    }

    fn term(&self, node: &NodeRef, expected: Option<SortId>) -> Term {
        stacker::maybe_grow(64 << 10, 4 << 20, || self.term_inside(node, expected))
    }

    fn term_inside(&self, node: &NodeRef, expected: Option<SortId>) -> Term {
        let typer = self.typer;
        let term = match &node.kind {
            NodeKind::Token(sort, text) => Term::Token(*sort, text.clone()),
            NodeKind::Variable(name) => {
                Term::Variable(name.clone(), self.sorts.get(name).copied().unwrap_or(SortId::K))
            }
            NodeKind::ConfigVariable(name) => {
                self.config_variable(name, expected.unwrap_or(SortId::ITEM))
            }
            NodeKind::Cast(sort, a) => self.term(a, Some(*sort)),
            NodeKind::Project(sort, a) => self.project(*sort, self.term(a, None)),
            NodeKind::Rewrite(a, b) => {
                let right = self.term(b, typer.right_sort(a, expected));
                // Not `Term::rewrite`, because `X => X` is a step, even if it changes nothing.
                return Term::Rewrite(Box::new(self.term(a, expected)), Box::new(right));
            }
            NodeKind::Alias(a, b) if is_variable(b) => self.alias(a, b, expected),
            NodeKind::Alias(a, b) => self.alias(b, a, expected),
            NodeKind::Apply(production, parts) => self.apply(*production, parts, expected),
            _ => self.group(node),
        };
        self.fit(term, expected)
    }

    /// Terms that hold other terms without being an operation of the language.
    fn group(&self, node: &NodeRef) -> Term {
        let terms = |parts: &[NodeRef], sort| parts.iter().map(|a| self.term(a, sort)).collect();
        match &node.kind {
            NodeKind::Sequence(parts) => Term::Sequence(terms(parts, Some(SortId::K))).flat(),
            NodeKind::Cells(parts) => Term::Cells(terms(parts, None)).flat(),
            NodeKind::Cell(cell, dots, a) => {
                let content = self.typer.cells.cell(*cell).content;
                Term::Cell(*cell, *dots, Box::new(self.term(a, content)))
            }
            _ => unreachable!("a rule stands at the top, and elements only in a parser"),
        }
    }

    fn alias(&self, node: &NodeRef, variable: &NodeRef, expected: Option<SortId>) -> Term {
        let Term::Variable(name, sort) = self.term(variable, expected) else {
            unreachable!("`visit` has checked it")
        };
        Term::Alias(Box::new(self.term(node, expected)), name, sort)
    }

    fn apply(&self, production: ProductionId, args: &[NodeRef], expected: Option<SortId>) -> Term {
        let language = self.typer.language;
        let production = self.typer.overload_for(production, expected);
        let sorts = arguments(language, production);
        let same = expected.unwrap_or_else(|| {
            let same = args.iter().zip(&sorts).filter(|(_, sort)| **sort == SortId::SAME);
            let found = same.map(|(arg, _)| self.term(arg, None).sort(language));
            found.reduce(|a, b| if self.typer.fits(a, b) { b } else { a }).unwrap_or(SortId::K)
        });
        let args: Vec<Term> = args
            .iter()
            .zip(&sorts)
            .map(|(arg, &sort)| {
                self.term(arg, Some(if sort == SortId::SAME { same } else { sort }))
            })
            .collect();
        let production = self.smallest_overload(production, &args);
        Term::Apply(self.typer.symbol(production), same, args)
    }

    /// Of the productions that say the same, the one with the smallest sorts that fit.
    fn smallest_overload(&self, mut production: ProductionId, args: &[Term]) -> ProductionId {
        // An empty list stays the one that was written.
        if args.is_empty() {
            return production;
        }
        let Typer { language, overloads, .. } = self.typer;
        let fits = |small: ProductionId| {
            args.iter().zip(arguments(language, small)).all(|(arg, sort)| self.has_sort(arg, sort))
        };
        let mut smaller: Vec<ProductionId> = overloads
            .iter()
            .filter(|(small, large)| *large == production && fits(*small))
            .map(|&(small, _)| small)
            .collect();
        smaller.sort_unstable();
        for small in smaller {
            if small != production && (overloads.contains(&(small, production))) {
                production = small;
            }
        }
        production
    }

    /// Whether a term, or both sides of it, belongs to a sort.
    fn has_sort(&self, term: &Term, sort: SortId) -> bool {
        match term {
            Term::Rewrite(left, right) => self.has_sort(left, sort) && self.has_sort(right, sort),
            other => self.typer.grammar.order.is_below(other.sort(self.typer.language), sort),
        }
    }

    /// Makes a list with one element where a list is wanted and an element was written.
    fn fit(&self, term: Term, expected: Option<SortId>) -> Term {
        let Some(expected) = expected else { return term };
        let sort = term.sort(self.typer.language);
        let order = &self.typer.grammar.order;
        if expected == SortId::SAME || sort == SortId::SAME || order.is_below(sort, expected) {
            return term;
        }
        let list = self.typer.smallest_list(|list| {
            order.is_below(sort, list.element) && order.is_below(list.sort, expected)
        });
        let Some(list) = list else { return term };
        let empty = self.typer.smallest_list(|empty| order.is_below(empty.sort, list.sort));
        let [cons, empty] = [list.cons, empty.unwrap_or(list).empty].map(|p| self.typer.symbol(p));
        Term::Apply(cons, SortId::K, vec![term, Term::Apply(empty, SortId::K, Vec::new())])
    }

    fn project(&self, sort: SortId, term: Term) -> Term {
        let language = self.typer.language;
        let name = format!("project:{}", language.sort_name(sort));
        let symbol = language.find_symbol(&name).expect("every sort has this function");
        Term::Apply(symbol, sort, vec![term])
    }

    /// `$PGM` in a configuration.
    fn config_variable(&self, name: &str, sort: SortId) -> Term {
        let sort = if sort == SortId::K { SortId::ITEM } else { sort };
        let language = self.typer.language;
        let lookup = language.find_symbol("Map:lookup").expect("the library is always there");
        let map = language.find_sort("Map").expect("the library is always there");
        let key = Term::Token(SortId::CONFIG_VARIABLE, name.to_owned());
        let init = Term::Variable("Init".into(), map);
        self.project(sort, Term::Apply(lookup, SortId::K, vec![init, key]))
    }
}
