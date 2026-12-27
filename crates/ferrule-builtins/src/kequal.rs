//! `KEQUAL`: whether two terms of any sort are the same.

use crate::Builtin;
use crate::call::{Call, Problem};

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "KEQUAL.eq", args: 2, run: |call| call.answer(equal(call)?) },
    Builtin { hook: "KEQUAL.ne", args: 2, run: |call| call.answer(!equal(call)?) },
    Builtin {
        hook: "KEQUAL.ite",
        args: 3,
        run: |call| Ok(if call.bool(0)? { call.args[1] } else { call.args[2] }),
    },
];

fn equal(call: &Call) -> Result<bool, Problem> {
    let (a, b) = (call.args[0], call.args[1]);
    if a != b && call.store.may_be_equal(a, b) {
        return Err(Problem::Unknown);
    }
    Ok(a == b)
}
