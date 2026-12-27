//! `BOOL`: true and false.

use crate::Builtin;
use crate::call::{Call, Outcome, Problem};
use ferrule_term::TermId;

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "BOOL.not", args: 1, run: |call| call.answer(!call.bool(0)?) },
    Builtin { hook: "BOOL.and", args: 2, run: |call| decided(call, false) },
    Builtin { hook: "BOOL.andThen", args: 2, run: |call| decided(call, false) },
    Builtin { hook: "BOOL.or", args: 2, run: |call| decided(call, true) },
    Builtin { hook: "BOOL.orElse", args: 2, run: |call| decided(call, true) },
    Builtin {
        hook: "BOOL.implies",
        args: 2,
        run: |call| call.answer(!call.bool(0)? || call.bool(1)?),
    },
    Builtin { hook: "BOOL.xor", args: 2, run: |call| call.answer(call.bool(0)? != call.bool(1)?) },
    Builtin { hook: "BOOL.eq", args: 2, run: |call| call.answer(call.bool(0)? == call.bool(1)?) },
    Builtin { hook: "BOOL.ne", args: 2, run: |call| call.answer(call.bool(0)? != call.bool(1)?) },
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
