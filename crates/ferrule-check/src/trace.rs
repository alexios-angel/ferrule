//! Finds the place in the source of a program where a difference comes from.

use crate::compare::{Address, What};
use crate::pair::Did;
use ferrule_symbolic::{Question, Side};
use ferrule_term::{TermId, View};

/// What the cell `<at>` had when a program did what is asked for. `None` if it never did, or if
/// the program doesn't say where its parts come from.
pub(crate) fn find(
    question: &mut Question,
    side: &mut Side,
    (program, input): (TermId, TermId),
    what: &What,
) -> Option<i64> {
    let mut term = question.first(side, program, input).ok()?;
    let mut found = None;
    let mut before = progress(side, term, what);
    loop {
        let (next, finished) = question.step(side, term).ok()?;
        let after = progress(side, next, what);
        if after.is_some() && after != before {
            found = at(side, next);
        }
        (term, before) = (next, after);
        if finished {
            break;
        }
    }
    let is_end = matches!(what, What::Result | What::Undefined(_) | What::CallCount);
    let found = if is_end { at(side, term) } else { found };
    found.filter(|&at| at != 0)
}

fn at(side: &Side, term: TermId) -> Option<i64> {
    match side.store.view(side.cell(term, "<at>")?) {
        View::Int(at) => i64::try_from(&*at.to_big()).ok(),
        _ => None,
    }
}

/// Something that changes when the program does what is asked for.
fn progress(side: &mut Side, term: TermId, what: &What) -> Option<TermId> {
    match what {
        What::Target(call) | What::Argument(call, _) => {
            (count(side, term) > *call).then_some(TermId::TRUE)
        }
        What::Memory(address) => {
            let memory = side.cell(term, "<memory>")?;
            byte(side, memory, address)
        }
        What::MemoryAtCall(call, address) if count(side, term) <= *call => {
            let memory = side.cell(term, "<memory>")?;
            byte(side, memory, address)
        }
        _ => None,
    }
}

/// How many calls a program has made.
fn count(side: &Side, term: TermId) -> usize {
    side.calls(term).map_or(0, |calls| calls.len())
}

/// The byte that a memory without unknown values has at an address.
fn byte(side: &mut Side, mut memory: TermId, Address(width, address): &Address) -> Option<TermId> {
    let address = side.store.bits(*width, address);
    loop {
        let parts = side.store.parts(memory);
        let found = match parts[..] {
            [_, written] => match side.store.view(written) {
                View::Map(written) => side.store.get(written, address),
                _ => return None,
            },
            [byte] => Some(byte),
            _ => return None,
        };
        match found {
            Some(found) => {
                return matches!(side.store.view(found), View::Bits(_)).then_some(found);
            }
            None => memory = parts[0],
        }
    }
}

/// What a program did there.
pub(crate) fn describe(side: &mut Side, end: TermId, what: &What) -> Did {
    let calls = side.calls(end).unwrap_or_default();
    let about = |words: &str, term: Option<TermId>, missing: &str| match term {
        Some(_) => Did { words: words.to_owned(), term },
        None => Did { words: missing.to_owned(), term },
    };
    let call = |call: usize| calls.get(call);
    match what {
        What::CallCount => Did { words: format!("makes {} calls", calls.len()), term: None },
        What::Target(at) => about("calls", call(*at).map(|call| call.target), "makes no such call"),
        What::Argument(at, index) => {
            let argument = call(*at).and_then(|call| call.arguments.get(*index));
            about("passes", argument.copied(), "passes nothing")
        }
        What::Memory(address) => {
            let memory = side.cell(end, "<memory>");
            let byte = memory.and_then(|memory| self::byte(side, memory, address));
            about("leaves the byte", byte, "leaves something unknown")
        }
        What::MemoryAtCall(at, address) => {
            let byte = call(*at).and_then(|call| self::byte(side, call.memory, address));
            about("has the byte", byte, "has something unknown")
        }
        What::Result | What::Undefined(_) => about("ends with", side.only_term(end), "doesn't end"),
    }
}
