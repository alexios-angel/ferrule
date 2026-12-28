//! Works out the sorts of variables, and turns syntax trees into terms.
//!
//! A variable has the largest sort that fits everywhere it stands. If a text can be read in several
//! ways, the one with the largest sorts for its variables is meant.

mod build;

use crate::cells::Cells;
use crate::grammar::{Grammar, Slot, Yields, arguments};
use crate::language::{Kind, Language, List, ProductionId, Role, SortId, SymbolId};
use crate::source::{Place, Problem, problem};
use crate::term::{Side, Term};
use crate::tree::{Node, NodeKind, NodeRef, describe};
use build::Builder;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// The body of a sentence, and its conditions.
pub(crate) struct Typed {
    pub(crate) body: Term,
    pub(crate) requires: Option<Term>,
    pub(crate) ensures: Option<Term>,
}

/// What is known about the sort of a variable.
#[derive(Default)]
struct Bounds {
    /// The sorts of the places where it stands.
    below: Vec<SortId>,
    /// The sorts that casts give it.
    casts: Vec<SortId>,
}

type Sorts = BTreeMap<Arc<str>, SortId>;

/// For each variable, where it stands and what that says about its sort.
type AllBounds = BTreeMap<Arc<str>, (Place, Bounds)>;

pub(crate) struct Typer<'t> {
    pub(crate) language: &'t Language,
    pub(crate) grammar: &'t Grammar,
    pub(crate) cells: &'t Cells,
    pub(crate) overloads: &'t HashSet<(ProductionId, ProductionId)>,
}

impl Typer<'_> {
    /// Chooses the right way to read a text, and gives its term.
    pub(crate) fn choose(
        &self,
        ways: &[NodeRef],
        expected: Option<SortId>,
    ) -> Result<Typed, Problem> {
        let mut first_problem = None;
        let mut fitting: Vec<(&NodeRef, Sorts)> = Vec::new();
        for way in ways {
            match self.sorts(way, expected) {
                Ok(sorts) => fitting.push((way, sorts)),
                Err(found) => first_problem = first_problem.or(Some(found)),
            }
        }
        if let (Some(found), []) = (first_problem, &fitting[..]) {
            return Err(found);
        }
        let mut typed: Vec<(&NodeRef, Typed)> = Vec::new();
        for (way, sorts) in &fitting {
            if fitting.iter().any(|(_, other)| self.is_larger(other, sorts)) {
                continue;
            }
            let found = Builder { typer: self, sorts }.whole(way, expected);
            if typed.iter().all(|(_, other)| other.body != found.body) {
                typed.push((way, found));
            }
        }
        while let [.., (one, _), (other, _)] = &typed[..] {
            let worse = self.worse(one, other)?;
            typed.swap_remove(typed.len() - worse);
        }
        Ok(typed.pop().expect("a way that nothing beats is left").1)
    }

    /// Which of the last two ways the definition doesn't want: 2 for the first one, or 1.
    fn worse(&self, one: &NodeRef, other: &NodeRef) -> Result<usize, Problem> {
        let (one, other) = difference(one, other).unwrap_or((one, other));
        let [rank, other_rank] = [one, other].map(|node| self.rank(node));
        if rank == other_rank {
            let [a, b] = [one, other].map(|node| describe(self.language, node));
            return problem(one.place, format!("this can be read as {a} or as {b}"));
        }
        Ok(if rank > other_rank { 1 } else { 2 })
    }

    /// How much a definition wants a tree to be read this way.
    fn rank(&self, node: &NodeRef) -> i32 {
        let NodeKind::Apply(production, _) = node.kind else { return 0 };
        let attributes = &self.language.production(production).attributes;
        i32::from(attributes.has("prefer")) - i32::from(attributes.has("avoid"))
    }

    /// Whether the variables have larger sorts in the first than in the second.
    fn is_larger(&self, a: &Sorts, b: &Sorts) -> bool {
        a != b
            && a.len() == b.len()
            && a.iter().zip(b).all(|((name, large), (other, small))| {
                name == other && self.grammar.order.is_below(*small, *large)
            })
    }

    /// The sorts of the variables, if the tree makes sense.
    fn sorts(&self, node: &NodeRef, expected: Option<SortId>) -> Result<Sorts, Problem> {
        let mut bounds = AllBounds::new();
        self.visit(node, expected, Side::Left, &mut bounds)?;
        let mut sorts = Sorts::new();
        for (name, (place, bounds)) in bounds {
            let sort = self.sort_of(&name, &bounds).map_err(|message| (place, message))?;
            sorts.insert(name, sort);
        }
        Ok(sorts)
    }

    fn sort_of(&self, name: &str, bounds: &Bounds) -> Result<SortId, String> {
        if let [cast, casts @ ..] = &bounds.casts[..] {
            return self.cast_sort(name, *cast, casts, &bounds.below);
        }
        let found = self.largest_sorts(&bounds.below);
        let names = |sorts: &[SortId]| -> Vec<&str> {
            sorts.iter().map(|&sort| self.language.sort_name(sort)).collect()
        };
        match found[..] {
            [sort] => Ok(sort),
            [] => {
                let sorts = names(&bounds.below).join(" and ");
                Err(format!("no sort of the variable '{name}' fits {sorts}"))
            }
            [a, b, ..] => {
                let sorts = names(&[a, b]).join(" or ");
                Err(format!("the variable '{name}' can have the sort {sorts}: say which"))
            }
        }
    }

    /// The sorts that belong to all of these, without those that belong to another one of them.
    fn largest_sorts(&self, above: &[SortId]) -> Vec<SortId> {
        let Some(&first) = above.first() else { return vec![SortId::K] };
        let order = &self.grammar.order;
        let fits_all = |sort: &&SortId| above.iter().all(|&large| order.is_below(**sort, large));
        let all: Vec<SortId> = order.below(first).iter().filter(fits_all).copied().collect();
        let is_beaten =
            |sort| all.iter().any(|&other| other != sort && order.is_below(sort, other));
        let mut found: Vec<SortId> = all.iter().copied().filter(|&sort| !is_beaten(sort)).collect();
        found.sort_unstable();
        found
    }

    /// The sort that a cast gives a variable, if it fits everywhere.
    fn cast_sort(
        &self,
        name: &str,
        cast: SortId,
        others: &[SortId],
        below: &[SortId],
    ) -> Result<SortId, String> {
        let names = |other| [cast, other].map(|sort| self.language.sort_name(sort));
        if let Some(&other) = others.iter().find(|&&other| other != cast) {
            let [a, b] = names(other);
            return Err(format!("the variable '{name}' has the sorts {a} and {b}"));
        }
        if let Some(&large) = below.iter().find(|&&large| !self.fits(cast, large)) {
            let [a, b] = names(large);
            return Err(format!("the variable '{name}' has the sort {a}, and {b} is needed"));
        }
        Ok(cast)
    }

    /// Whether something of a sort can stand where another sort is wanted.
    fn fits(&self, small: SortId, large: SortId) -> bool {
        small == SortId::SAME || large == SortId::SAME || self.grammar.loose.is_below(small, large)
    }

    fn visit(
        &self,
        node: &NodeRef,
        expected: Option<SortId>,
        side: Side,
        bounds: &mut AllBounds,
    ) -> Result<(), Problem> {
        stacker::maybe_grow(64 << 10, 4 << 20, || {
            let misfit = self.own_sort(node).zip(expected);
            let Some((found, wanted)) = misfit.filter(|&(found, wanted)| !self.fits(found, wanted))
            else {
                return self.visit_inside(node, expected, side, bounds);
            };
            if let NodeKind::Apply(production, args) = &node.kind
                && let smaller = self.overload_for(*production, expected)
                && smaller != *production
            {
                let kind = NodeKind::Apply(smaller, args.clone());
                return self.visit(
                    &Arc::new(Node { place: node.place, kind }),
                    expected,
                    side,
                    bounds,
                );
            }
            let [found, wanted] = [found, wanted].map(|sort| self.language.sort_name(sort));
            problem(node.place, format!("this is a {found}, and a {wanted} is needed"))
        })
    }

    /// Notes the sort that is wanted for each part.
    fn visit_inside(
        &self,
        node: &NodeRef,
        expected: Option<SortId>,
        side: Side,
        bounds: &mut AllBounds,
    ) -> Result<(), Problem> {
        match &node.kind {
            NodeKind::Token(..) | NodeKind::ConfigVariable(_) => Ok(()),
            NodeKind::Variable(name) => {
                bounds_of(bounds, name, node).below.extend(expected);
                Ok(())
            }
            NodeKind::Cast(sort, a) => {
                if let NodeKind::Variable(name) = &a.kind {
                    bounds_of(bounds, name, a).casts.push(*sort);
                }
                self.visit(a, Some(*sort), side, bounds)
            }
            NodeKind::Project(_, a) => self.visit(a, Some(SortId::K), side, bounds),
            NodeKind::Rewrite(a, b) => {
                self.visit(a, expected, Side::Left, bounds)?;
                self.visit(b, self.right_sort(a, expected), Side::Right, bounds)
            }
            NodeKind::Alias(a, b) if is_variable(a) || is_variable(b) => {
                [a, b].into_iter().try_for_each(|part| self.visit(part, expected, side, bounds))
            }
            NodeKind::Alias(..) => problem(node.place, "'#as' needs a variable on one side"),
            NodeKind::Rule(a, requires, ensures) => {
                self.visit(a, expected, side, bounds)?;
                self.visit_conditions(requires.iter().chain(ensures), bounds)
            }
            NodeKind::Sequence(parts) => self.visit_sequence(parts, side, bounds),
            NodeKind::Cell(cell, _, a) => {
                self.visit(a, self.cells.cell(*cell).content, side, bounds)
            }
            NodeKind::Cells(parts) => self.visit_cells(node, parts, side, bounds),
            NodeKind::Apply(production, parts) => {
                let sorts = arguments(self.language, *production).into_iter();
                let mut parts = parts.iter().zip(sorts.map(|sort| match sort {
                    SortId::SAME => expected,
                    _ => Some(sort),
                }));
                parts.try_for_each(|(a, sort)| self.visit(a, sort, side, bounds))
            }
            NodeKind::Elements(_) => unreachable!("only a parser of programs makes them"),
        }
    }

    fn visit_conditions<'n>(
        &self,
        mut conditions: impl Iterator<Item = &'n NodeRef>,
        bounds: &mut AllBounds,
    ) -> Result<(), Problem> {
        conditions.try_for_each(|node| self.visit(node, Some(SortId::BOOL), Side::Right, bounds))
    }

    fn visit_sequence(
        &self,
        items: &[NodeRef],
        side: Side,
        bounds: &mut AllBounds,
    ) -> Result<(), Problem> {
        for (index, item) in items.iter().enumerate() {
            let is_item = side == Side::Left && index + 1 < items.len();
            let sort = Some(if is_item { SortId::ITEM } else { SortId::K });
            if let NodeKind::Rewrite(left, right) = &item.kind {
                // One item can become several, or none.
                self.visit(left, sort, Side::Left, bounds)?;
                self.visit(right, Some(SortId::K), Side::Right, bounds)?;
            } else {
                self.visit(item, sort, side, bounds)?;
            }
        }
        Ok(())
    }

    fn visit_cells(
        &self,
        node: &NodeRef,
        cells: &[NodeRef],
        side: Side,
        bounds: &mut AllBounds,
    ) -> Result<(), Problem> {
        if !cells.is_empty() && cells.iter().all(is_variable) {
            return problem(node.place, "one of these has to be a cell");
        }
        for cell in cells {
            if !self.can_be_cells(cell) {
                return problem(cell.place, "only cells can stand beside a cell");
            }
            self.visit(cell, None, side, bounds)?;
        }
        Ok(())
    }

    /// The production itself or, if its sort is too large here, the largest one that says the same
    /// and fits.
    fn overload_for(&self, production: ProductionId, expected: Option<SortId>) -> ProductionId {
        let sort = |id: ProductionId| self.language.production(id).sort;
        let Some(expected) = expected.filter(|&wanted| !self.fits(sort(production), wanted)) else {
            return production;
        };
        let smaller = self.overloads.iter().filter(|(_, large)| *large == production);
        let fitting: Vec<ProductionId> =
            smaller.map(|(small, _)| *small).filter(|&id| self.fits(sort(id), expected)).collect();
        let is_largest = |id: &&ProductionId| {
            !fitting.iter().any(|&other| other != **id && self.overloads.contains(&(**id, other)))
        };
        // The smallest number is taken, so that the answer never depends on a hash.
        fitting.iter().filter(is_largest).min().copied().unwrap_or(production)
    }

    fn can_be_cells(&self, node: &NodeRef) -> bool {
        match &node.kind {
            NodeKind::Rewrite(a, b) => self.can_be_cells(a) && self.can_be_cells(b),
            NodeKind::Variable(_) | NodeKind::Cells(_) => true,
            _ => self
                .own_sort(node)
                .is_some_and(|sort| self.grammar.accepts(Slot::Cells, Yields::Sort(sort))),
        }
    }

    /// The sort that is wanted right of a `=>`. What replaces a function call has to be one of its
    /// results.
    fn right_sort(&self, left: &NodeRef, expected: Option<SortId>) -> Option<SortId> {
        let NodeKind::Apply(production, _) = left.kind else { return expected };
        let is_function = self.language.symbol(self.symbol(production)).role != Role::Constructor;
        let sort = self.language.production(production).sort;
        if sort != SortId::SAME && (is_function || expected.is_none()) {
            return Some(sort);
        }
        expected
    }

    /// The sort of a tree, if that doesn't depend on where it stands.
    fn own_sort(&self, node: &NodeRef) -> Option<SortId> {
        match &node.kind {
            NodeKind::Apply(production, _) => Some(self.language.production(*production).sort),
            NodeKind::Token(sort, _) | NodeKind::Cast(sort, _) | NodeKind::Project(sort, _) => {
                Some(*sort)
            }
            NodeKind::Sequence(_) => Some(SortId::K),
            NodeKind::Cell(cell, _, _) => Some(self.cells.cell(*cell).sort),
            _ => None,
        }
    }

    /// Of the lists for which the test holds, the one with the smallest sort.
    fn smallest_list(&self, test: impl Fn(&List) -> bool) -> Option<&List> {
        let order = &self.grammar.order;
        let is_visible = |list: &&List| self.grammar.productions.contains(&list.cons);
        let lists: Vec<&List> =
            self.language.lists.iter().filter(is_visible).filter(|list| test(list)).collect();
        let is_smallest = |list: &&&List| {
            !lists
                .iter()
                .any(|other| other.sort != list.sort && order.is_below(other.sort, list.sort))
        };
        lists.iter().find(is_smallest).copied()
    }

    fn symbol(&self, production: ProductionId) -> SymbolId {
        match self.language.production(production).kind {
            Kind::Symbol(symbol) => symbol,
            _ => unreachable!("only a production with a symbol is applied"),
        }
    }
}

/// What is known about a variable, which stands here as well.
fn bounds_of<'b>(bounds: &'b mut AllBounds, name: &Arc<str>, node: &Node) -> &'b mut Bounds {
    let known = bounds.entry(name.clone()).or_default();
    known.0 = node.place;
    &mut known.1
}

fn is_variable(node: &NodeRef) -> bool {
    match &node.kind {
        NodeKind::Variable(_) => true,
        NodeKind::Cast(_, inside) => is_variable(inside),
        _ => false,
    }
}

/// The first place where two trees differ.
fn difference<'n>(a: &'n NodeRef, b: &'n NodeRef) -> Option<(&'n NodeRef, &'n NodeRef)> {
    let same_top = match (&a.kind, &b.kind) {
        (NodeKind::Apply(a, _), NodeKind::Apply(b, _)) => a == b,
        (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b),
    };
    let (inside_a, inside_b) = (parts(a), parts(b));
    if same_top && inside_a.len() == inside_b.len() && !inside_a.is_empty() {
        return inside_a.iter().zip(inside_b).find_map(|(a, b)| difference(a, b));
    }
    (a != b).then_some((a, b))
}

/// The trees directly below one.
fn parts(node: &Node) -> Vec<&NodeRef> {
    match &node.kind {
        NodeKind::Apply(_, parts)
        | NodeKind::Sequence(parts)
        | NodeKind::Cells(parts)
        | NodeKind::Elements(parts) => parts.iter().collect(),
        NodeKind::Rewrite(a, b) | NodeKind::Alias(a, b) => vec![a, b],
        NodeKind::Cast(_, a) | NodeKind::Project(_, a) | NodeKind::Cell(_, _, a) => vec![a],
        NodeKind::Rule(a, b, c) => {
            [Some(a), b.as_ref(), c.as_ref()].into_iter().flatten().collect()
        }
        NodeKind::Token(..) | NodeKind::Variable(_) | NodeKind::ConfigVariable(_) => Vec::new(),
    }
}
