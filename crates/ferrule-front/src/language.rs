//! The sorts, productions and symbols of a language.

mod declare;
mod order;

pub(crate) use order::{Order, reachable};

use crate::attributes::Attributes;
use crate::source::{Place, Problem, number};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(crate) struct SortId(pub(crate) u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(crate) struct SymbolId(pub(crate) u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(crate) struct ProductionId(pub(crate) u32);

impl SortId {
    /// Sequences of computations.
    pub(crate) const K: SortId = SortId(0);
    /// One computation. Every other sort belongs to it.
    pub(crate) const ITEM: SortId = SortId(1);
    /// In a symbol such as `#if`, any sort, but the same one everywhere.
    pub(crate) const SAME: SortId = SortId(2);
    pub(crate) const BOOL: SortId = SortId(3);
    pub(crate) const CONFIG_VARIABLE: SortId = SortId(4);
}

/// The module of what every rule can use without importing it, such as `isExp`.
pub(crate) const EVERYWHERE: usize = usize::MAX;

#[derive(Default)]
pub(crate) struct Sort {
    pub(crate) name: String,
    /// Whether a declaration was seen, and not only a use.
    pub(crate) declared: bool,
    pub(crate) attributes: Attributes,
    /// Whether its values are words, such as numbers and names.
    pub(crate) has_tokens: bool,
}

/// An operation as it appears in KORE.
#[derive(Clone)]
pub(crate) struct Symbol {
    /// Its label, such as `_+Int_`.
    pub(crate) name: String,
    pub(crate) args: Vec<SortId>,
    pub(crate) result: SortId,
    pub(crate) role: Role,
    pub(crate) hook: Option<String>,
    /// How it was declared, if it is there once for each width.
    pub(crate) widths: Option<Widths>,
}

/// An operation such as `roundMInt`, which has the width of its argument and the one of its result
/// as parameters.
#[derive(Clone)]
pub(crate) struct Widths {
    /// The label without the widths.
    pub(crate) label: String,
    /// Each parameter, and the width that it has here.
    pub(crate) values: Vec<(String, String)>,
    /// The sorts of the arguments and of the result, as they were written.
    pub(crate) sorts: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Role {
    Constructor,
    Function,
    Total,
    /// Rules replace it before anything runs.
    Macro,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Part {
    Terminal(String),
    Regex(String),
    Sort(SortId),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Symbol(SymbolId),
    /// Its text is a value.
    Token,
    /// It only groups, as round brackets do.
    Bracket,
    /// `Exp ::= Int`.
    Subsort(SortId),
}

/// One way to write a term of a sort.
#[derive(Clone)]
pub(crate) struct Production {
    pub(crate) place: Place,
    pub(crate) module: usize,
    pub(crate) sort: SortId,
    pub(crate) parts: Vec<Part>,
    pub(crate) kind: Kind,
    pub(crate) attributes: Attributes,
}

/// `Exps ::= List{Exp, ","}`.
#[derive(Clone)]
pub(crate) struct List {
    pub(crate) sort: SortId,
    pub(crate) element: SortId,
    pub(crate) separator: String,
    pub(crate) nonempty: bool,
    pub(crate) cons: ProductionId,
    pub(crate) empty: ProductionId,
}

/// Everything that the `syntax` sentences say.
#[derive(Default)]
pub(crate) struct Language {
    pub(crate) sorts: Vec<Sort>,
    sort_names: HashMap<String, SortId>,
    pub(crate) symbols: Vec<Symbol>,
    symbol_names: HashMap<String, SymbolId>,
    pub(crate) productions: Vec<Production>,
    pub(crate) lists: Vec<List>,
    /// Pairs where the first binds tighter than the second.
    pub(crate) priorities: HashSet<(ProductionId, ProductionId)>,
    /// Pairs of a parent and what can't be its leftmost child.
    pub(crate) not_left: HashSet<(ProductionId, ProductionId)>,
    /// The same for its rightmost child.
    pub(crate) not_right: HashSet<(ProductionId, ProductionId)>,
}

impl Language {
    /// The sort with this name, which is new if it wasn't there.
    pub(crate) fn sort(&mut self, name: &str) -> SortId {
        if let Some(&sort) = self.sort_names.get(name) {
            return sort;
        }
        let sort = SortId(number(self.sorts.len()));
        self.sort_names.insert(name.to_owned(), sort);
        self.sorts.push(Sort { name: name.to_owned(), ..Sort::default() });
        sort
    }

    pub(crate) fn declare_sort(&mut self, name: &str) -> SortId {
        let sort = self.sort(name);
        self.sorts[sort.0 as usize].declared = true;
        sort
    }

    pub(crate) fn find_sort(&self, name: &str) -> Option<SortId> {
        let sort = self.sort_names.get(name).copied()?;
        self.sorts[sort.0 as usize].declared.then_some(sort)
    }

    pub(crate) fn sort_name(&self, sort: SortId) -> &str {
        &self.sorts[sort.0 as usize].name
    }

    pub(crate) fn hook(&self, sort: SortId) -> &str {
        self.sorts[sort.0 as usize].attributes.text("hook").unwrap_or_default()
    }

    pub(crate) fn symbol(&self, symbol: SymbolId) -> &Symbol {
        &self.symbols[symbol.0 as usize]
    }

    pub(crate) fn production(&self, production: ProductionId) -> &Production {
        &self.productions[production.0 as usize]
    }

    pub(crate) fn find_symbol(&self, name: &str) -> Option<SymbolId> {
        self.symbol_names.get(name).copied()
    }

    /// The function that makes new values of a sort from a number, for variables such as `!X`.
    pub(crate) fn generator(&self, sort: SortId) -> Option<SymbolId> {
        let mut productions = self.productions.iter();
        let is_generator = |p: &&Production| p.sort == sort && p.attributes.has("freshGenerator");
        match productions.find(is_generator)?.kind {
            Kind::Symbol(symbol) => Some(symbol),
            _ => None,
        }
    }

    /// The `unit`, `element` or `concat` of a sort such as `Map`.
    pub(crate) fn collection(&self, sort: SortId, part: &str) -> Option<SymbolId> {
        let name = self.sorts[sort.0 as usize].attributes.text(part)?;
        self.find_symbol(name)
    }

    /// Adds a symbol. One with the same name and sorts is the same symbol.
    pub(crate) fn add_symbol(&mut self, symbol: Symbol) -> Result<SymbolId, String> {
        if let Some(&id) = self.symbol_names.get(&symbol.name) {
            let known = self.symbol(id);
            if known.args == symbol.args && known.result == symbol.result {
                return Ok(id);
            }
            return Err(format!("a second symbol has the name '{}'", symbol.name));
        }
        let id = SymbolId(number(self.symbols.len()));
        self.symbol_names.insert(symbol.name.clone(), id);
        self.symbols.push(symbol);
        Ok(id)
    }

    /// Adds a way to write a term that no module declares.
    pub(crate) fn add_everywhere(&mut self, sort: SortId, parts: Vec<Part>, kind: Kind) {
        let attributes = Attributes::default();
        let place = Place::default();
        self.productions.push(Production {
            place,
            module: EVERYWHERE,
            sort,
            parts,
            kind,
            attributes,
        });
    }

    /// The first sort that is used and never declared.
    pub(crate) fn undeclared(&self) -> Option<Problem> {
        self.productions.iter().find_map(|production| {
            let sorts = sorts_in(&production.parts);
            let sort = sorts.iter().find(|sort| !self.sorts[sort.0 as usize].declared)?;
            Some((production.place, format!("unknown sort '{}'", self.sort_name(*sort))))
        })
    }

    /// Each pair of productions with the same `overload` where the first is about smaller sorts.
    pub(crate) fn overloads(&self, order: &Order) -> Vec<(ProductionId, ProductionId)> {
        let all = self.productions.iter().enumerate();
        let mut groups: BTreeMap<&str, Vec<(ProductionId, &Production)>> = BTreeMap::new();
        for (index, production) in all {
            if let Some(group) = production.attributes.text("overload") {
                groups.entry(group).or_default().push((ProductionId(number(index)), production));
            }
        }
        let pairs = groups.values().flat_map(|group| {
            group.iter().flat_map(move |&small| group.iter().map(move |&large| (small, large)))
        });
        let is_smaller = |((a, small), (b, large)): &((_, &Production), (_, &Production))| {
            let (args, others) = (sorts_in(&small.parts), sorts_in(&large.parts));
            a != b
                && order.is_below(small.sort, large.sort)
                && args.len() == others.len()
                && args.iter().zip(&others).all(|(&a, &b)| order.is_below(a, b))
        };
        pairs.filter(is_smaller).map(|((small, _), (large, _))| (small, large)).collect()
    }
}

pub(crate) fn sorts_in(parts: &[Part]) -> Vec<SortId> {
    let sorts = parts.iter().filter_map(|part| match part {
        Part::Sort(sort) => Some(*sort),
        _ => None,
    });
    sorts.collect()
}
