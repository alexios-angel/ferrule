//! `STRING`: text. A place in it is counted in characters, not in bytes.

use crate::Builtin;
use crate::call::{Call, Outcome, Problem, check_size};
use ferrule_term::View;
use num_bigint::BigInt;
use std::cmp::Ordering;

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "STRING.concat", args: 2, run: concat },
    Builtin {
        hook: "STRING.length",
        args: 1,
        run: |call| call.count(call.string(0)?.chars().count()),
    },
    Builtin { hook: "STRING.eq", args: 2, run: |call| compare(call, Ordering::is_eq) },
    Builtin { hook: "STRING.ne", args: 2, run: |call| compare(call, Ordering::is_ne) },
    Builtin { hook: "STRING.lt", args: 2, run: |call| compare(call, Ordering::is_lt) },
    Builtin { hook: "STRING.le", args: 2, run: |call| compare(call, Ordering::is_le) },
    Builtin { hook: "STRING.gt", args: 2, run: |call| compare(call, Ordering::is_gt) },
    Builtin { hook: "STRING.ge", args: 2, run: |call| compare(call, Ordering::is_ge) },
    Builtin { hook: "STRING.chr", args: 1, run: from_code },
    Builtin { hook: "STRING.ord", args: 1, run: to_code },
    Builtin { hook: "STRING.substr", args: 3, run: substring },
    Builtin { hook: "STRING.find", args: 3, run: |call| find(call, false, starts_with) },
    Builtin { hook: "STRING.rfind", args: 3, run: |call| find(call, true, starts_with) },
    Builtin { hook: "STRING.findChar", args: 3, run: |call| find(call, false, starts_with_any) },
    Builtin { hook: "STRING.rfindChar", args: 3, run: |call| find(call, true, starts_with_any) },
    Builtin { hook: "STRING.replaceAll", args: 3, run: |call| replace(call, usize::MAX) },
    Builtin { hook: "STRING.replaceFirst", args: 3, run: |call| replace(call, 1) },
    Builtin { hook: "STRING.replace", args: 4, run: |call| replace(call, call.place(3)?) },
    Builtin {
        hook: "STRING.countAllOccurrences",
        args: 2,
        run: |call| call.count(count(call.string(0)?, call.string(1)?)),
    },
    Builtin { hook: "STRING.int2string", args: 1, run: |call| to_digits(call, 10) },
    Builtin { hook: "STRING.base2string", args: 2, run: |call| to_digits(call, base(call)?) },
    Builtin { hook: "STRING.string2int", args: 1, run: |call| from_digits(call, 10) },
    Builtin { hook: "STRING.string2base", args: 2, run: |call| from_digits(call, base(call)?) },
    Builtin { hook: "STRING.token2string", args: 1, run: from_token },
    Builtin { hook: "STRING.string2token", args: 1, run: to_token },
];

fn concat(call: &mut Call) -> Outcome {
    let text = [call.string(0)?, call.string(1)?].concat();
    Ok(call.store.string(&text))
}

/// Compares the codes of the characters, which UTF-8 keeps in order.
fn compare(call: &mut Call, test: fn(Ordering) -> bool) -> Outcome {
    call.answer(test(call.string(0)?.cmp(call.string(1)?)))
}

fn from_code(call: &mut Call) -> Outcome {
    let code = u32::try_from(call.place(0)?).ok().and_then(char::from_u32);
    let text = code.ok_or(Problem::Undefined)?.to_string();
    Ok(call.store.string(&text))
}

fn to_code(call: &mut Call) -> Outcome {
    let mut characters = call.string(0)?.chars();
    match (characters.next(), characters.next()) {
        (Some(character), None) => Ok(call.store.small_int(u32::from(character).into())),
        _ => Err(Problem::Undefined),
    }
}

/// The byte at which the character with this number starts. The end of the text counts as well.
fn offset(text: &str, place: usize) -> Result<usize, Problem> {
    if text.is_ascii() {
        return if place <= text.len() { Ok(place) } else { Err(Problem::Undefined) };
    }
    let mut starts = text.char_indices().map(|(start, _)| start).chain([text.len()]);
    starts.nth(place).ok_or(Problem::Undefined)
}

fn substring(call: &mut Call) -> Outcome {
    let text = call.string(0)?;
    let (start, end) = (offset(text, call.place(1)?)?, offset(text, call.place(2)?)?);
    let text = text.get(start..end).ok_or(Problem::Undefined)?.to_owned();
    Ok(call.store.string(&text))
}

fn starts_with(text: &str, wanted: &str) -> bool {
    text.starts_with(wanted)
}

fn starts_with_any(text: &str, characters: &str) -> bool {
    text.chars().next().is_some_and(|character| characters.contains(character))
}

/// Looks for the first place from the given one on, or for the last place up to it, and gives -1
/// if there is none. As in K, an empty text is in front of each character and not at the end, and
/// it has no last place.
fn find(call: &mut Call, backwards: bool, test: fn(&str, &str) -> bool) -> Outcome {
    let (text, wanted) = (call.string(0)?, call.string(1)?);
    let length = text.chars().count();
    let from = call.place(2)?;
    let test = |&place: &usize| offset(text, place).is_ok_and(|start| test(&text[start..], wanted));
    let place = if backwards {
        (0..=from.min(length)).rev().find(test).filter(|_| !wanted.is_empty())
    } else {
        (from..length).find(test)
    };
    let place = place.map_or(-1, |place| place as i64);
    Ok(call.store.small_int(place))
}

/// How often a text is in another one. As in K, an empty text is in front of each character.
fn count(text: &str, wanted: &str) -> usize {
    if wanted.is_empty() { text.chars().count() } else { text.matches(wanted).count() }
}

fn replace(call: &mut Call, times: usize) -> Outcome {
    let (text, old, new) = (call.string(0)?, call.string(1)?, call.string(2)?);
    let found = count(text, old).min(times);
    check_size(text.len() as u64 + (found as u64).saturating_mul(new.len() as u64))?;
    let text = text.replacen(old, new, found);
    Ok(call.store.string(&text))
}

fn base(call: &Call) -> Result<u32, Problem> {
    let base = u32::try_from(call.place(1)?).map_err(|_| Problem::Undefined)?;
    if (2..=36).contains(&base) { Ok(base) } else { Err(Problem::Undefined) }
}

fn to_digits(call: &mut Call, base: u32) -> Outcome {
    let text = call.int(0)?.to_big().to_str_radix(base);
    Ok(call.store.string(&text))
}

/// Reads digits, with at most one sign in front.
fn from_digits(call: &mut Call, base: u32) -> Outcome {
    let text = call.string(0)?;
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(base)) {
        return Err(Problem::Undefined);
    }
    let value = BigInt::parse_bytes(text.as_bytes(), base).ok_or(Problem::Undefined)?;
    Ok(call.store.int(&value))
}

fn from_token(call: &mut Call) -> Outcome {
    match call.view(0) {
        View::Token { text, .. } => Ok(text),
        _ => Err(Problem::Unknown),
    }
}

fn to_token(call: &mut Call) -> Outcome {
    let text = call.string(0)?.to_owned();
    Ok(call.store.token(call.sort, &text))
}
