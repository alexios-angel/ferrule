//! Terms whose sorts are known: rules and programs on their way to KORE.

use crate::language::{Language, SortId, SymbolId};
use std::sync::Arc;

/// A cell of the configuration.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct CellId(pub(crate) u32);

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Term {
    /// The sort fills in the parameter of a symbol such as `#if`. Others don't look at it.
    Apply(SymbolId, SortId, Vec<Term>),
    Token(SortId, String),
    Variable(Arc<str>, SortId),
    Rewrite(Box<Term>, Box<Term>),
    /// Joined with `~>`. If the last item has the sort K, it stands for the rest.
    Sequence(Vec<Term>),
    Alias(Box<Term>, Arc<str>, SortId),
    /// A cell of a rule, and whether it has dots at each end.
    Cell(CellId, [bool; 2], Box<Term>),
    /// Several cells, or none.
    Cells(Vec<Term>),
}

/// The left or the right side of every `=>`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Side {
    Left,
    Right,
}

impl Term {
    pub(crate) fn rewrite(left: Term, right: Term) -> Term {
        if left == right { left } else { Term::Rewrite(Box::new(left), Box::new(right)) }
    }

    /// The same term with every direct part changed.
    pub(crate) fn map(mut self, change: &mut dyn FnMut(Term) -> Term) -> Term {
        // Any term will do as long as the part is away.
        let mut replace = |part: &mut Term| {
            let old = std::mem::replace(part, Term::Cells(Vec::new()));
            *part = change(old);
        };
        match &mut self {
            Term::Apply(_, _, parts) | Term::Sequence(parts) | Term::Cells(parts) => {
                parts.iter_mut().for_each(replace);
            }
            Term::Rewrite(left, right) => {
                replace(left);
                replace(right);
            }
            Term::Alias(term, _, _) | Term::Cell(_, _, term) => replace(term),
            Term::Token(..) | Term::Variable(..) => {}
        }
        self
    }

    pub(crate) fn parts(&self) -> Vec<&Term> {
        match self {
            Term::Apply(_, _, parts) | Term::Sequence(parts) | Term::Cells(parts) => {
                parts.iter().collect()
            }
            Term::Rewrite(left, right) => vec![left, right],
            Term::Alias(term, _, _) | Term::Cell(_, _, term) => vec![term],
            Term::Token(..) | Term::Variable(..) => Vec::new(),
        }
    }

    /// Calls a function on the term and everything in it.
    pub(crate) fn visit<'t>(&'t self, see: &mut dyn FnMut(&'t Term)) {
        see(self);
        for part in self.parts() {
            part.visit(see);
        }
    }

    /// The variables in it, each time that they stand there.
    pub(crate) fn names(&self) -> Vec<Arc<str>> {
        let mut names = Vec::new();
        self.visit(&mut |term| {
            if let Term::Variable(name, _) | Term::Alias(_, name, _) = term {
                names.push(name.clone());
            }
        });
        names
    }

    pub(crate) fn any(&self, test: &dyn Fn(&Term) -> bool) -> bool {
        test(self) || self.parts().into_iter().any(|part| part.any(test))
    }

    pub(crate) fn has_rewrite(&self) -> bool {
        self.any(&|term| matches!(term, Term::Rewrite(..)))
    }

    /// One side of every rewrite in the term.
    pub(crate) fn side(self, side: Side) -> Term {
        match self {
            Term::Rewrite(left, right) => {
                (if side == Side::Left { *left } else { *right }).side(side)
            }
            // What the left side calls by a name, the right side can only use.
            Term::Alias(_, name, sort) if side == Side::Right => Term::Variable(name, sort),
            other => other.map(&mut |part| part.side(side)).flat(),
        }
    }

    /// Joins sequences in sequences, and cells in cells.
    pub(crate) fn flat(self) -> Term {
        match self {
            Term::Sequence(items) => {
                let items = items.into_iter().flat_map(|item| match item {
                    Term::Sequence(items) => items,
                    other => vec![other],
                });
                Term::Sequence(items.collect())
            }
            Term::Cells(cells) => {
                let cells = cells.into_iter().flat_map(|cell| match cell {
                    Term::Cells(cells) => cells,
                    other => vec![other],
                });
                Term::Cells(cells.collect())
            }
            other => other,
        }
    }

    pub(crate) fn sort(&self, language: &Language) -> SortId {
        match self {
            Term::Apply(symbol, same, _) => match language.symbol(*symbol).result {
                SortId::SAME => *same,
                result => result,
            },
            Term::Token(sort, _) | Term::Variable(_, sort) | Term::Alias(_, _, sort) => *sort,
            Term::Rewrite(left, _) => left.sort(language),
            Term::Sequence(_) | Term::Cell(..) | Term::Cells(_) => SortId::K,
        }
    }

    /// Replaces variables.
    pub(crate) fn replace(self, with: &dyn Fn(&str, SortId) -> Option<Term>) -> Term {
        match self {
            Term::Variable(ref name, sort) => with(name, sort).unwrap_or(self),
            other => other.map(&mut |part| part.replace(with)).flat(),
        }
    }
}
