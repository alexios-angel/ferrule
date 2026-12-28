//! Operations that are only known by the table of built-in operations, such as those on floats.

use super::{Context, width};
use crate::op::{Op, ones};
use crate::value::ValueId;
use ferrule_builtins::{Builtin, Call, Outcome, Problem};
use ferrule_term::{SortId, Store, TermId, View};
use num_bigint::BigUint;

/// These have a result for every number of the right width. The one exception is `float2int`, which
/// needs a finite float and asks for one below. An operation that isn't here stops at an unknown
/// argument. Without that, a program that is undefined for some inputs could pass as defined.
pub(crate) const ALWAYS_DEFINED: &[&str] = &[
    "BITS.popcount",
    "BITS.lzcount",
    "BITS.fadd",
    "BITS.fsub",
    "BITS.fmul",
    "BITS.fdiv",
    "BITS.fneg",
    "BITS.fabs",
    "BITS.fsqrt",
    "BITS.fceil",
    "BITS.ffloor",
    "BITS.ftrunc",
    "BITS.fround",
    "BITS.feq",
    "BITS.flt",
    "BITS.fle",
    "BITS.fnan",
    "BITS.ffinite",
    "BITS.float2int",
    "BITS.int2float",
    "BITS.float2float",
];

impl Context {
    /// An operation that is only known by its results for numbers. The same arguments give the same
    /// result, and nothing else is said about it here.
    pub(crate) fn in_table(&mut self, hook: &str, call: &mut Call) -> Outcome {
        if !ALWAYS_DEFINED.contains(&hook) {
            return Err(Problem::Unknown);
        }
        let builtin = ferrule_builtins::find(hook).ok_or(Problem::Unknown)?;
        let (integer, number) = match hook {
            "BITS.int2float" => (true, Some(width(call, 1)?)),
            "BITS.float2float" => (false, Some(width(call, 1)?)),
            _ => (false, None),
        };
        let indices = 0..builtin.args - usize::from(number.is_some());
        let args = indices.map(|index| match integer {
            true => self.integer(call.store, call.args[index]),
            false => self.argument(call, index),
        });
        let args = args.collect::<Result<Vec<_>, _>>()?;
        if args.iter().any(|&arg| !integer && self.values.width(arg) != self.values.width(args[0]))
        {
            return Err(Problem::Undefined);
        }
        if hook == "BITS.float2int" {
            self.require_finite(call, args[0])?;
        }
        let (width, is_integer) = self.result_of(builtin, integer, number, &args)?;
        let sign = || BigUint::from(1u32) << (width - 1);
        let value = match hook {
            "BITS.fneg" => self.with_mask(Op::Xor, args[0], &sign()),
            "BITS.fabs" => self.with_mask(Op::And, args[0], &(sign() - 1u32)),
            _ => self.values.apply(Op::Table { builtin, integer, number }, width, &args),
        };
        Ok(match (hook, is_integer) {
            (_, true) => self.int_term(call.store, call.sort, value),
            ("BITS.feq" | "BITS.flt" | "BITS.fle" | "BITS.fnan" | "BITS.ffinite", _) => {
                self.bool_term(call.store, call.sort, value)
            }
            _ => self.bits_term(call.store, call.sort, value),
        })
    }

    fn with_mask(&mut self, op: Op, value: ValueId, mask: &BigUint) -> ValueId {
        let width = self.values.width(value);
        let mask = self.values.number(width, mask);
        self.values.apply(op, width, &[value, mask])
    }

    /// How many bits a result has, and whether it is an integer. That depends only on the widths of
    /// the arguments, so an application to zeros tells.
    fn result_of(
        &mut self,
        builtin: &'static Builtin,
        integer: bool,
        number: Option<u32>,
        args: &[ValueId],
    ) -> Result<(u32, bool), Problem> {
        let mut store = Store::new();
        let mut zeros: Vec<TermId> = args
            .iter()
            .map(|&arg| match integer {
                true => store.small_int(0),
                false => store.bits(self.values.width(arg), &BigUint::ZERO),
            })
            .collect();
        zeros.extend(number.map(|number| store.small_int(number.into())));
        let sort = SortId(0);
        let mut call = Call { store: &mut store, args: &zeros, sort, width: 0, names: &[] };
        let result = (builtin.run)(&mut call)?;
        match store.view(result) {
            View::Bits(bits) => Ok((bits.width, false)),
            View::Bool(_) => Ok((1, false)),
            // The largest float of 32 bits is less than 2^128, and that of 64 bits less than 2^1024.
            View::Int(_) if self.values.width(args[0]) == 32 => Ok((130, true)),
            View::Int(_) => Ok((1026, true)),
            _ => Err(Problem::Unknown),
        }
    }

    /// Only a finite float has an integer near it.
    fn require_finite(&mut self, call: &mut Call, float: ValueId) -> Result<(), Problem> {
        let (is_odd, _) = self.is_odd(float).ok_or(Problem::Unknown)?;
        let is_finite = self.values.not(is_odd);
        self.require(call, is_finite)
    }

    /// Whether a float is an infinity or not a number, and where its fraction ends. The exponent
    /// says that.
    fn is_odd(&mut self, float: ValueId) -> Option<(ValueId, u32)> {
        let (low, width) = match self.values.width(float) {
            32 => (23, 8),
            64 => (52, 11),
            _ => return None,
        };
        let exponent = self.values.part(float, low, width);
        let most = self.values.number(width, &ones(width));
        Some((self.values.equal(exponent, most), low))
    }

    pub(super) fn kind_of_float(&mut self, hook: &str, call: &mut Call) -> Outcome {
        let float = self.argument(call, 0)?;
        let Some((is_odd, end)) = self.is_odd(float) else { return self.in_table(hook, call) };
        let is_kind = if hook == "BITS.ffinite" {
            self.values.not(is_odd)
        } else {
            let (fraction, zero) = (self.values.part(float, 0, end), self.values.small(end, 0));
            let is_infinite = self.values.equal(fraction, zero);
            let is_nan = self.values.not(is_infinite);
            self.values.and(is_odd, is_nan)
        };
        Ok(self.bool_term(call.store, call.sort, is_kind))
    }
}
