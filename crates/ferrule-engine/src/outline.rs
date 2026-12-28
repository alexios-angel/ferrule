//! The outer cells that every rewrite rule takes apart and builds again in the same way.
//!
//! A configuration is a few cells inside each other, and a step changes only what is in some of
//! them. So the machine keeps just the parts inside, one in each of its first registers, and builds
//! the cells around them when somebody wants to see the configuration.

use crate::parts::{collection, number};
use crate::ways::Way;
use ferrule_kore::{Definition, Rule};
use ferrule_term::{SortId, Store, SymbolId, TermId, View};

/// One place in the outline.
#[derive(Clone, Copy)]
enum Cell {
    /// A symbol that is always there, with this many places inside.
    Outer(SymbolId, u32),
    /// Anything of this sort.
    Inner(SortId),
}

/// The places of a configuration, each before those that are inside it.
#[derive(Default)]
pub(crate) struct Outline(Vec<Cell>);

impl Outline {
    /// The outline of a term that nothing is known about.
    pub(crate) fn any(sort: SortId) -> Outline {
        Outline(vec![Cell::Inner(sort)])
    }

    /// Whatever the two sides of all these rules have in common.
    pub(crate) fn common(
        definition: &Definition,
        ways: &[Way],
        rules: &[&Rule],
        sort: SortId,
    ) -> Outline {
        let mut cells = Vec::new();
        let sides: Vec<TermId> = rules.iter().flat_map(|rule| [rule.left, rule.right]).collect();
        let mut pending = vec![(sides, sort)];
        while let Some((terms, sort)) = pending.pop() {
            let Some(symbol) = common_symbol(definition, ways, &terms) else {
                cells.push(Cell::Inner(sort));
                continue;
            };
            let sorts = &definition.symbol(symbol).args;
            cells.push(Cell::Outer(symbol, number(sorts.len())));
            for (place, &sort) in sorts.iter().enumerate().rev() {
                let inside = terms.iter().map(|&term| match definition.store.view(term) {
                    View::App { args, .. } => args[place],
                    _ => unreachable!("they all have the same symbol"),
                });
                pending.push((inside.collect(), sort));
            }
        }
        Outline(cells)
    }

    /// The sorts of the parts inside.
    pub(crate) fn sorts(&self) -> Vec<SortId> {
        let inner = |cell: &Cell| match *cell {
            Cell::Inner(sort) => Some(sort),
            Cell::Outer(..) => None,
        };
        self.0.iter().filter_map(inner).collect()
    }

    /// The parts of a term inside the outline. If the term has another form, gives the place where
    /// it differs.
    pub(crate) fn take_apart(&self, store: &Store, term: TermId) -> Result<Vec<TermId>, TermId> {
        let mut parts = Vec::new();
        let mut pending = vec![term];
        for cell in &self.0 {
            let term = pending.pop().expect("a symbol has as many arguments as places");
            match (cell, store.view(term)) {
                (Cell::Inner(_), _) => parts.push(term),
                (Cell::Outer(wanted, _), View::App { symbol, args }) if symbol == *wanted => {
                    pending.extend(args.iter().rev());
                }
                _ => return Err(term),
            }
        }
        Ok(parts)
    }

    /// Builds the whole term from the parts inside.
    pub(crate) fn build(&self, store: &mut Store, parts: &[TermId]) -> TermId {
        let mut parts = parts.iter().rev();
        let mut done = Vec::new();
        // From the last place to the first, so what is inside a cell is there before the cell.
        for cell in self.0.iter().rev() {
            let term = match *cell {
                Cell::Inner(_) => *parts.next().expect("there is a part for each place"),
                Cell::Outer(symbol, count) => {
                    let mut args = done.split_off(done.len() - count as usize);
                    args.reverse();
                    store.app(symbol, &args)
                }
            };
            done.push(term);
        }
        done[0]
    }
}

/// The symbol that all these terms have, if it is a plain constructor.
fn common_symbol(definition: &Definition, ways: &[Way], terms: &[TermId]) -> Option<SymbolId> {
    let symbol_of = |&term: &TermId| match definition.store.view(term) {
        View::App { symbol, .. } => Some(symbol),
        _ => None,
    };
    let symbol = symbol_of(terms.first()?)?;
    let plain = matches!(ways[symbol.0 as usize], Way::Build)
        && definition.symbol(symbol).role == ferrule_kore::Role::Constructor
        && definition.symbol(symbol).overloads.is_empty()
        && collection(definition, symbol).is_none();
    (plain && terms.iter().all(|term| symbol_of(term) == Some(symbol))).then_some(symbol)
}
