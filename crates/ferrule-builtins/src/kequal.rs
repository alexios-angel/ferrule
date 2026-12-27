//! `KEQUAL`: whether two terms of any sort are the same.

use crate::Builtin;
use crate::call::{Call, Problem};

pub(crate) const TABLE: &[Builtin] = &[
    Builtin { hook: "KEQUAL.eq", run: |call| call.answer(equal(call)?) },
    Builtin { hook: "KEQUAL.ne", run: |call| call.answer(!equal(call)?) },
    Builtin {
        hook: "KEQUAL.ite",
        run: |call| Ok(if call.bool(0)? { call.args[1] } else { call.args[2] }),
    },
];

fn equal(call: &Call) -> Result<bool, Problem> {
    let same = call.args[0] == call.args[1];
    if !same {
        call.is_certain(call.args.iter().copied())?;
    }
    Ok(same)
}
