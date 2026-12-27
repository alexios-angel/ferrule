//! `SET`: sets of terms.

use crate::Builtin;
use crate::call::{Call, Outcome, Problem};
use ferrule_term::{Collection, TermId, View};

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "SET.unit", args: 0, run: |call| Ok(call.store.empty_set(call.sort)) },
    Builtin { hook: "SET.element", args: 1, run: element },
    Builtin {
        hook: "SET.concat",
        args: 2,
        run: |call| Ok(call.store.union(call.set(0)?, call.set(1)?)),
    },
    Builtin {
        hook: "SET.union",
        args: 2,
        run: |call| Ok(call.store.union(call.set(0)?, call.set(1)?)),
    },
    Builtin {
        hook: "SET.in",
        args: 2,
        run: |call| call.answer(call.has_key(call.set(1)?, call.args[0])?),
    },
    Builtin {
        hook: "SET.size",
        args: 1,
        run: |call| call.count(call.settled(call.set(0)?)?.size as usize),
    },
    Builtin { hook: "SET.intersection", args: 2, run: |call| keep(call, true) },
    Builtin { hook: "SET.difference", args: 2, run: |call| keep(call, false) },
    Builtin { hook: "SET.inclusion", args: 2, run: inclusion },
    Builtin { hook: "SET.choice", args: 1, run: |call| call.choose(call.set(0)?) },
    Builtin { hook: "SET.set2list", args: 1, run: to_list },
    Builtin { hook: "SET.list2set", args: 1, run: from_list },
];

fn element(call: &mut Call) -> Outcome {
    call.make_set(call.args)
}

/// The items in an order that depends on nothing else.
fn to_list(call: &mut Call) -> Outcome {
    let items = call.store.items(call.settled(call.set(0)?)?);
    Ok(call.store.list(call.sort, &items))
}

fn from_list(call: &mut Call) -> Outcome {
    let items = call.list(0)?.to_vec();
    call.make_set(&items)
}

/// The items of the first set that are, or are not, in the second.
fn keep(call: &mut Call, shared: bool) -> Outcome {
    let (set, other) = (call.set(0)?, call.set(1)?);
    let mut result = call.args[0];
    for item in call.store.items(set) {
        if call.has_key(other, item)? != shared {
            let View::Set(set) = call.store.view(result) else { unreachable!("it stays a set") };
            result = call.store.remove_item(set, item);
        }
    }
    Ok(result)
}

fn inclusion(call: &mut Call) -> Outcome {
    let (small, large) = (call.set(0)?, call.set(1)?);
    let found: Result<Vec<bool>, Problem> =
        call.store.items(small).into_iter().map(|item| call.has_key(large, item)).collect();
    call.answer(found?.into_iter().all(|found| found))
}

impl Call<'_> {
    pub(crate) fn make_set(&mut self, items: &[TermId]) -> Outcome {
        let mut result = self.store.empty_set(self.sort);
        for &item in items {
            let View::Set(set) = self.store.view(result) else { unreachable!("it stays a set") };
            result = self.store.insert_item(set, item);
        }
        Ok(result)
    }

    /// The collection, if its order can't change any more. Unknown items or keys can turn out to be
    /// anything, and two unknown items of a set even the same one.
    pub(crate) fn settled(&self, collection: Collection) -> Result<Collection, Problem> {
        if collection.size > 1 && self.store.has_unknown_keys(collection) {
            return Err(Problem::Unknown);
        }
        Ok(collection)
    }

    /// One item of a set or one key of a map. Equal collections always give the same one.
    // ponytail: K promises to do this without looking at every item; do so if a profile asks for it.
    pub(crate) fn choose(&self, collection: Collection) -> Outcome {
        let items = self.store.items(self.settled(collection)?);
        items.first().copied().ok_or(Problem::Undefined)
    }

    /// Whether a set has this item, or a map this key.
    pub(crate) fn has_key(&self, collection: Collection, key: TermId) -> Result<bool, Problem> {
        if self.store.get(collection, key).is_some() {
            return Ok(true);
        }
        let keys = || self.store.items(collection).into_iter().chain([key]);
        // Looking at every key is only needed when something is unknown.
        if self.store.has_unknowns(key) || self.store.has_unknown_keys(collection) {
            self.is_certain(keys())?;
        }
        Ok(false)
    }
}
