//! `MAP`: maps from terms to terms.

use crate::Builtin;
use crate::call::{Call, Outcome, Problem};
use ferrule_term::{TermId, View};

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "MAP.unit", args: 0, run: |call| Ok(call.store.empty_map(call.sort)) },
    Builtin { hook: "MAP.element", args: 2, run: element },
    Builtin { hook: "MAP.concat", args: 2, run: concat },
    Builtin { hook: "MAP.lookup", args: 2, run: |call| lookup(call)?.ok_or(Problem::Undefined) },
    Builtin {
        hook: "MAP.lookupOrDefault",
        args: 3,
        run: |call| Ok(lookup(call)?.unwrap_or(call.args[2])),
    },
    Builtin { hook: "MAP.update", args: 3, run: update },
    Builtin { hook: "MAP.updateAll", args: 2, run: update_all },
    Builtin { hook: "MAP.remove", args: 2, run: |call| remove(call, &[call.args[1]]) },
    Builtin {
        hook: "MAP.removeAll",
        args: 2,
        run: |call| remove(call, &call.store.items(call.set(1)?)),
    },
    Builtin { hook: "MAP.difference", args: 2, run: difference },
    Builtin {
        hook: "MAP.in_keys",
        args: 2,
        run: |call| call.answer(call.has_key(call.map(1)?, call.args[0])?),
    },
    Builtin { hook: "MAP.keys", args: 1, run: keys },
    Builtin { hook: "MAP.keys_list", args: 1, run: |call| sides(call, |entry| entry.0) },
    Builtin { hook: "MAP.values", args: 1, run: |call| sides(call, |entry| entry.1) },
    Builtin { hook: "MAP.choice", args: 1, run: |call| call.choose(call.map(0)?) },
    Builtin { hook: "MAP.size", args: 1, run: |call| call.count(call.map(0)?.size as usize) },
    Builtin { hook: "MAP.inclusion", args: 2, run: inclusion },
];

fn element(call: &mut Call) -> Outcome {
    let empty = call.store.empty_map(call.sort);
    let View::Map(map) = call.store.view(empty) else { unreachable!("it was just made") };
    Ok(call.store.insert_entry(map, call.args[0], call.args[1]))
}

/// Two maps put together. If they share a key, there is no such map.
fn concat(call: &mut Call) -> Outcome {
    let (a, b) = (call.map(0)?, call.map(1)?);
    let (small, large) = if a.size < b.size { (a, b) } else { (b, a) };
    for (key, _) in call.store.entries(small) {
        if call.has_key(large, key)? {
            return Err(Problem::Undefined);
        }
    }
    Ok(call.store.update(large, small))
}

fn lookup(call: &Call) -> Result<Option<TermId>, Problem> {
    let (map, key) = (call.map(0)?, call.args[1]);
    call.has_key(map, key)?;
    Ok(call.store.get(map, key))
}

fn update(call: &mut Call) -> Outcome {
    let map = call.map(0)?;
    call.has_key(map, call.args[1])?;
    Ok(call.store.insert_entry(map, call.args[1], call.args[2]))
}

/// The first map with the entries of the second, which win.
fn update_all(call: &mut Call) -> Outcome {
    let (map, with) = (call.map(0)?, call.map(1)?);
    for (key, _) in call.store.entries(with) {
        call.has_key(map, key)?;
    }
    Ok(call.store.update(map, with))
}

fn remove(call: &mut Call, keys: &[TermId]) -> Outcome {
    let mut result = call.args[0];
    for &key in keys {
        let View::Map(map) = call.store.view(result) else { return Err(Problem::Unknown) };
        if call.has_key(map, key)? {
            result = call.store.remove_entry(map, key);
        }
    }
    Ok(result)
}

/// The first map without the entries that the second one has as well.
fn difference(call: &mut Call) -> Outcome {
    let (map, other) = (call.map(0)?, call.map(1)?);
    let mut shared = Vec::new();
    for (key, value) in call.store.entries(other) {
        if call.has_key(map, key)? && call.has_value(map, key, value)? {
            shared.push(key);
        }
    }
    remove(call, &shared)
}

fn inclusion(call: &mut Call) -> Outcome {
    let (small, large) = (call.map(0)?, call.map(1)?);
    for (key, value) in call.store.entries(small) {
        if !call.has_key(large, key)? || !call.has_value(large, key, value)? {
            return call.answer(false);
        }
    }
    call.answer(true)
}

fn keys(call: &mut Call) -> Outcome {
    let keys = call.store.items(call.map(0)?);
    call.make_set(&keys)
}

/// The keys or the values as a list, in an order that depends on the keys only.
fn sides(call: &mut Call, side: fn((TermId, TermId)) -> TermId) -> Outcome {
    let map = call.settled(call.map(0)?)?;
    let items: Vec<TermId> = call.store.entries(map).into_iter().map(side).collect();
    Ok(call.store.list(call.sort, &items))
}

impl Call<'_> {
    /// Whether a key that a map has stands for this value.
    fn has_value(
        &self,
        map: ferrule_term::Collection,
        key: TermId,
        value: TermId,
    ) -> Result<bool, Problem> {
        let found = self.store.get(map, key).expect("the caller has checked the key");
        if found != value {
            self.is_certain([found, value])?;
        }
        Ok(found == value)
    }
}
