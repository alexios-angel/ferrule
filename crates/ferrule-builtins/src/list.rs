//! `LIST`: lists of terms.

use crate::Builtin;
use crate::call::{Call, Outcome, Problem};
use ferrule_term::{Int, TermId, View};

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "LIST.unit", args: 0, run: |call| Ok(call.store.list(call.sort, &[])) },
    Builtin {
        hook: "LIST.element",
        args: 1,
        run: |call| Ok(call.store.list(call.sort, call.args)),
    },
    Builtin { hook: "LIST.concat", args: 2, run: concat },
    Builtin { hook: "LIST.push", args: 2, run: push },
    Builtin { hook: "LIST.get", args: 2, run: get },
    Builtin { hook: "LIST.getMInt", args: 2, run: get },
    Builtin { hook: "LIST.update", args: 3, run: update },
    Builtin { hook: "LIST.updateMInt", args: 3, run: update },
    Builtin { hook: "LIST.range", args: 3, run: range },
    Builtin { hook: "LIST.size", args: 1, run: |call| call.count(call.list(0)?.len()) },
    Builtin { hook: "LIST.sizeMInt", args: 1, run: |call| call.count_bits(call.list(0)?.len()) },
    Builtin { hook: "LIST.in", args: 2, run: contains },
    Builtin { hook: "LIST.make", args: 2, run: make },
    Builtin { hook: "LIST.updateAll", args: 3, run: update_all },
    Builtin { hook: "LIST.fill", args: 4, run: fill },
];

/// The item at a place. Negative numbers count from the end.
fn get(call: &mut Call) -> Outcome {
    let items = call.list(0)?;
    let place = match call.view(1) {
        View::Int(Int::Small(place)) if place < 0 => {
            let back = usize::try_from(place.unsigned_abs()).unwrap_or(usize::MAX);
            items.len().checked_sub(back).ok_or(Problem::Undefined)?
        }
        _ => call.place(1)?,
    };
    items.get(place).copied().ok_or(Problem::Undefined)
}

fn concat(call: &mut Call) -> Outcome {
    let items = [call.list(0)?, call.list(1)?].concat();
    Ok(call.store.list(call.sort, &items))
}

fn push(call: &mut Call) -> Outcome {
    let items = [&call.args[..1], call.list(1)?].concat();
    Ok(call.store.list(call.sort, &items))
}

/// Changes one item. Unlike `get`, this takes no negative numbers.
fn update(call: &mut Call) -> Outcome {
    let (mut items, place) = (call.list(0)?.to_vec(), call.place(1)?);
    *items.get_mut(place).ok_or(Problem::Undefined)? = call.args[2];
    Ok(call.store.list(call.sort, &items))
}

/// The list without some items at the front and some at the back.
fn range(call: &mut Call) -> Outcome {
    let (items, front, back) = (call.list(0)?, call.place(1)?, call.place(2)?);
    let end = items.len().checked_sub(back).ok_or(Problem::Undefined)?;
    let items = items.get(front..end).ok_or(Problem::Undefined)?.to_vec();
    Ok(call.store.list(call.sort, &items))
}

fn contains(call: &mut Call) -> Outcome {
    let (term, items) = (call.args[0], call.list(1)?);
    if items.contains(&term) {
        return call.answer(true);
    }
    call.is_certain(items.iter().copied().chain([term]))?;
    call.answer(false)
}

fn make(call: &mut Call) -> Outcome {
    let length = call.length(0)?;
    let items = vec![call.args[1]; length];
    Ok(call.store.list(call.sort, &items))
}

/// Replaces the items from a place on by those of another list.
fn update_all(call: &mut Call) -> Outcome {
    let (mut items, start, with) = (call.list(0)?.to_vec(), call.place(1)?, call.list(2)?);
    some(&mut items, start, with.len())?.copy_from_slice(with);
    Ok(call.store.list(call.sort, &items))
}

/// Replaces some items by copies of one term.
fn fill(call: &mut Call) -> Outcome {
    let (mut items, start, length) = (call.list(0)?.to_vec(), call.place(1)?, call.place(2)?);
    some(&mut items, start, length)?.fill(call.args[3]);
    Ok(call.store.list(call.sort, &items))
}

/// This many items from a place on, which all have to be there.
fn some(items: &mut [TermId], start: usize, length: usize) -> Result<&mut [TermId], Problem> {
    let end = start.checked_add(length).ok_or(Problem::Undefined)?;
    items.get_mut(start..end).ok_or(Problem::Undefined)
}
