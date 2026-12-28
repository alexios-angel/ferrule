//! What the terms of a rule are made of.

use ferrule_kore::{CollectionSymbols, Definition, readable};
use ferrule_term::{Store, SymbolId, TermId, View};

/// The parts that a collection is written with.
#[derive(Clone, Copy)]
pub(crate) enum Part {
    /// An item of a list or a set, or a key and its value.
    Element(TermId, Option<TermId>),
    /// Another collection.
    Collection(TermId),
}

/// The symbols of the collection that a symbol belongs to, if it is one of them.
pub(crate) fn collection(definition: &Definition, symbol: SymbolId) -> Option<CollectionSymbols> {
    let symbols = definition.sort(definition.symbol(symbol).result).kind.collection()?;
    [symbols.unit, symbols.element, symbols.concat].contains(&symbol).then_some(symbols)
}

/// Everything that a collection is put together from, in order.
pub(crate) fn parts(store: &Store, term: TermId, symbols: CollectionSymbols) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut pending = vec![term];
    while let Some(term) = pending.pop() {
        match store.view(term) {
            View::App { symbol, args } if symbol == symbols.concat => {
                pending.extend(args.iter().rev());
            }
            View::App { symbol, .. } if symbol == symbols.unit => {}
            View::App { symbol, args } if symbol == symbols.element => {
                parts.push(Part::Element(args[0], args.get(1).copied()));
            }
            // A part without variables is a finished collection already.
            View::List { items, .. } => {
                parts.extend(items.iter().map(|&item| Part::Element(item, None)));
            }
            View::Set(set) => {
                parts.extend(store.items(set).into_iter().map(|item| Part::Element(item, None)));
            }
            View::Map(map) => {
                let entries = store.entries(map).into_iter();
                parts.extend(entries.map(|(key, value)| Part::Element(key, Some(value))));
            }
            _ => parts.push(Part::Collection(term)),
        }
    }
    parts
}

/// The variables in a term, each as often as it occurs.
pub(crate) fn variables(definition: &Definition, term: TermId) -> Vec<TermId> {
    let mut variables = Vec::new();
    let mut pending = vec![term];
    while let Some(term) = pending.pop() {
        match definition.store.view(term) {
            View::Unknown { .. } => variables.push(term),
            View::App { args, .. } => pending.extend(args),
            // Everything else is finished, so there is no variable in it.
            _ => {}
        }
    }
    variables
}

/// The name of a symbol, as its author knows it.
pub(crate) fn name(definition: &Definition, symbol: SymbolId) -> String {
    readable(&definition.symbol(symbol).name)
}

pub(crate) fn number(length: usize) -> u32 {
    u32::try_from(length).expect("a definition has fewer than 2^32 parts")
}
