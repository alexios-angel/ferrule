//! `TERM`: operations on terms of any sort. K doesn't have them. They let a definition work on
//! code without a rule for each of its constructors.

use crate::Builtin;
use crate::call::{Call, Outcome, Problem};
use ferrule_term::{Collection, Store, TermId, View};
use std::collections::{HashMap, HashSet};

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "TERM.parts", args: 2, run: parts },
    Builtin { hook: "TERM.exchange", args: 2, run: exchange },
];

/// `parts(TERM, NAME)`: every part that the constructor with this name has made, or every word if
/// the name is empty. Each is there once, in the order in which they are written.
fn parts(call: &mut Call) -> Outcome {
    let View::String(name) = call.view(1) else { return Err(Problem::Unknown) };
    let mut open = vec![call.args[0]];
    let (mut seen, mut found) = (HashSet::new(), Vec::new());
    while let Some(term) = open.pop() {
        if !seen.insert(term) {
            continue;
        }
        let is_wanted = match call.store.view(term) {
            View::App { symbol, .. } => call.name(symbol) == name,
            View::Token { .. } => name.is_empty(),
            _ => false,
        };
        if is_wanted {
            found.push(term);
        }
        if !matches!(call.store.view(term), View::Token { .. }) {
            open.extend(call.store.parts(term).into_iter().rev());
        }
    }
    Ok(call.store.list(call.sort, &found))
}

/// `exchange(TERM, MAP)`: the term with each part that is a key of the map replaced by its value.
fn exchange(call: &mut Call) -> Outcome {
    let View::Map(map) = call.view(1) else { return Err(Problem::Unknown) };
    exchange_in(call.store, call.args[0], map, &mut HashMap::new())
}

fn exchange_in(
    store: &mut Store,
    term: TermId,
    map: Collection,
    done: &mut HashMap<TermId, TermId>,
) -> Outcome {
    if let Some(found) = store.get(map, term).or_else(|| done.get(&term).copied()) {
        return Ok(found);
    }
    let mut part = |store: &mut Store, part| {
        stacker::maybe_grow(1 << 16, 1 << 20, || exchange_in(store, part, map, done))
    };
    let result = match store.view(term) {
        View::App { symbol, args } => {
            let mut args = args.to_vec();
            for arg in &mut args {
                *arg = part(store, *arg)?;
            }
            store.app(symbol, &args)
        }
        View::List { sort, items } => {
            let mut items = items.to_vec();
            for item in &mut items {
                *item = part(store, *item)?;
            }
            store.list(sort, &items)
        }
        View::Map(_) | View::Set(_) => return Err(Problem::Unknown),
        _ => term,
    };
    done.insert(term, result);
    Ok(result)
}
