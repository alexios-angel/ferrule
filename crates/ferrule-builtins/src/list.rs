//! `LIST`: lists of terms.

use crate::Builtin;
use crate::call::{Call, Outcome, Problem, check_size};
use ferrule_term::{Int, TermId, View};

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "LIST.unit", run: |call| Ok(call.store.list(call.sort, &[])) },
    Builtin { hook: "LIST.element", run: |call| Ok(call.store.list(call.sort, call.args)) },
    Builtin { hook: "LIST.concat", run: concat },
    Builtin { hook: "LIST.push", run: push },
    Builtin { hook: "LIST.get", run: get },
    Builtin { hook: "LIST.getMInt", run: get },
    Builtin { hook: "LIST.update", run: update },
    Builtin { hook: "LIST.updateMInt", run: update },
    Builtin { hook: "LIST.range", run: range },
    Builtin { hook: "LIST.size", run: |call| call.count(call.list(0)?.len()) },
    Builtin { hook: "LIST.sizeMInt", run: |call| call.count_bits(call.list(0)?.len()) },
    Builtin { hook: "LIST.in", run: contains },
    Builtin { hook: "LIST.make", run: make },
    Builtin { hook: "LIST.updateAll", run: update_all },
    Builtin { hook: "LIST.fill", run: fill },
];

/// The item at a place. Negative numbers count from the end.
fn get(call: &mut Call) -> Outcome {
    let items = call.list(0)?;
    let place = match call.view(1) {
        View::Int(Int::Small(place)) if place < 0 => {
            let back = usize::try_from(place.unsigned_abs()).unwrap_or(usize::MAX);
            items.len().checked_sub(back).ok_or(Problem::Undefined)?
        }
        _ => call.index(1)?,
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
    let (mut items, place) = (call.list(0)?.to_vec(), call.index(1)?);
    *items.get_mut(place).ok_or(Problem::Undefined)? = call.args[2];
    Ok(call.store.list(call.sort, &items))
}

/// The list without some items at the front and some at the back.
fn range(call: &mut Call) -> Outcome {
    let (items, front, back) = (call.list(0)?, call.index(1)?, call.index(2)?);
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
    let length = call.index(0)?;
    check_size(length as u64)?;
    let items = vec![call.args[1]; length];
    Ok(call.store.list(call.sort, &items))
}

/// Replaces the items from a place on by those of another list.
fn update_all(call: &mut Call) -> Outcome {
    let (mut items, start, with) = (call.list(0)?.to_vec(), call.index(1)?, call.list(2)?);
    replace(&mut items, start, with)?;
    Ok(call.store.list(call.sort, &items))
}

/// Replaces some items by copies of one term.
fn fill(call: &mut Call) -> Outcome {
    let (mut items, start, length) = (call.list(0)?.to_vec(), call.index(1)?, call.index(2)?);
    check_size(length as u64)?;
    replace(&mut items, start, &vec![call.args[3]; length])?;
    Ok(call.store.list(call.sort, &items))
}

fn replace(items: &mut [TermId], start: usize, with: &[TermId]) -> Result<(), Problem> {
    let end = start.checked_add(with.len()).ok_or(Problem::Undefined)?;
    items.get_mut(start..end).ok_or(Problem::Undefined)?.copy_from_slice(with);
    Ok(())
}
