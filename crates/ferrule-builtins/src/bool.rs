//! `BOOL`: true and false.

use crate::Builtin;
use crate::call::{Call, Outcome, Problem};
use ferrule_term::TermId;

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "BOOL.not", run: |call| call.answer(!call.bool(0)?) },
    Builtin { hook: "BOOL.and", run: |call| decided(call, false) },
    Builtin { hook: "BOOL.andThen", run: |call| decided(call, false) },
    Builtin { hook: "BOOL.or", run: |call| decided(call, true) },
    Builtin { hook: "BOOL.orElse", run: |call| decided(call, true) },
    Builtin { hook: "BOOL.implies", run: |call| call.answer(!call.bool(0)? || call.bool(1)?) },
    Builtin { hook: "BOOL.xor", run: |call| call.answer(call.bool(0)? != call.bool(1)?) },
    Builtin { hook: "BOOL.eq", run: |call| call.answer(call.bool(0)? == call.bool(1)?) },
    Builtin { hook: "BOOL.ne", run: |call| call.answer(call.bool(0)? != call.bool(1)?) },
];

/// "And" and "or": one argument with the value `enough` decides, whatever the other one is.
fn decided(call: &mut Call, enough: bool) -> Outcome {
    if call.args.contains(&TermId::from_bool(enough)) {
        return call.answer(enough);
    }
    match (call.bool(0), call.bool(1)) {
        (Ok(_), Ok(_)) => call.answer(!enough),
        _ => Err(Problem::Unknown),
    }
}
