//! Operations on machine integers, integers and Booleans.

use super::{Context, check_width, number, width};
use crate::op::Op;
use crate::value::ValueId;
use ferrule_builtins::{Call, Outcome, Problem};
use ferrule_term::{Store, TermId, View};

/// What an operation on known values is for unknown ones.
#[derive(Clone, Copy)]
enum Meaning {
    /// Two values of the same width give another one.
    Math(Op),
    /// Two values of the same width give a Boolean. The second flag swaps them, and the last one
    /// says that the answer is the opposite: `a <= b` is `not (b < a)`.
    Test(Op, bool, bool),
    /// The same for integers.
    IntTest(Op, bool, bool),
    IntMath(Op),
    Boolean(Op),
}

fn meaning(hook: &str) -> Option<Meaning> {
    use Meaning::{Boolean, IntMath, IntTest, Math, Test};
    Some(match hook {
        "BITS.add" => Math(Op::Add),
        "BITS.mul" => Math(Op::Mul),
        "BITS.and" => Math(Op::And),
        "BITS.or" => Math(Op::Or),
        "BITS.xor" => Math(Op::Xor),
        "BITS.udiv" => Math(Op::Udiv),
        "BITS.urem" => Math(Op::Urem),
        "BITS.sdiv" => Math(Op::Sdiv),
        "BITS.srem" => Math(Op::Srem),
        "BITS.eq" => Test(Op::Eq, false, false),
        "BITS.ult" => Test(Op::Ult, false, false),
        "BITS.ule" => Test(Op::Ult, true, true),
        "BITS.slt" => Test(Op::Slt, false, false),
        "BITS.sle" => Test(Op::Slt, true, true),
        "INT.eq" => IntTest(Op::Eq, false, false),
        "INT.ne" => IntTest(Op::Eq, false, true),
        "INT.lt" => IntTest(Op::Slt, false, false),
        "INT.le" => IntTest(Op::Slt, true, true),
        "INT.gt" => IntTest(Op::Slt, true, false),
        "INT.ge" => IntTest(Op::Slt, false, true),
        "INT.add" => IntMath(Op::Add),
        "INT.mul" => IntMath(Op::Mul),
        "BOOL.and" | "BOOL.andThen" => Boolean(Op::And),
        "BOOL.or" | "BOOL.orElse" => Boolean(Op::Or),
        "BOOL.xor" | "BOOL.ne" => Boolean(Op::Xor),
        _ => return None,
    })
}

/// Operations.
impl Context {
    /// Applies a built-in operation to arguments of which some aren't known.
    pub fn compute(&mut self, hook: &'static str, call: &mut Call) -> Outcome {
        if let Some(meaning) = meaning(hook) {
            return self.simple(meaning, call);
        }
        let (group, name) = hook.split_once('.').expect("every hook has a group");
        match (group, name) {
            ("BITS", "shl" | "lshr" | "ashr") => self.shift(name, call),
            ("BITS", "neg" | "not" | "zext" | "sext" | "truncate" | "slice" | "concat") => {
                self.reshape(name, call)
            }
            ("BITS", "bits" | "unsigned" | "signed" | "width" | "pick") => self.convert(name, call),
            ("BITS", "sub") => {
                let [a, b] = self.alike(call)?;
                let value = self.values.minus(a, b);
                Ok(self.bits_term(call.store, call.sort, value))
            }
            ("BITS", "fnan" | "ffinite") => self.kind_of_float(hook, call),
            ("BITS", _) => self.in_table(hook, call),
            ("BOOL", "not" | "eq") => {
                let mut value = self.argument(call, 0)?;
                if name == "eq" {
                    let other = self.argument(call, 1)?;
                    value = self.values.apply(Op::Xor, 1, &[value, other]);
                }
                let value = self.values.not(value);
                Ok(self.bool_term(call.store, call.sort, value))
            }
            ("INT", "sub") => {
                let [a, b] = self.integers(call, 1)?;
                let value = self.values.minus(a, b);
                Ok(self.int_term(call.store, call.sort, value))
            }
            ("KEQUAL", "eq" | "ne") => {
                let mut same = self.same(call.store, call.args[0], call.args[1])?;
                if name == "ne" {
                    same = self.values.not(same);
                }
                Ok(self.bool_term(call.store, call.sort, same))
            }
            ("MEMORY", _) => self.with_memory(name, call),
            _ => Err(Problem::Unknown),
        }
    }

    fn simple(&mut self, meaning: Meaning, call: &mut Call) -> Outcome {
        match meaning {
            Meaning::Math(op) => {
                let args = self.alike(call)?;
                if matches!(op, Op::Udiv | Op::Urem | Op::Sdiv | Op::Srem) {
                    self.require_other_than_zero(call, args[1])?;
                }
                let value = self.values.apply(op, self.values.width(args[0]), &args);
                Ok(self.bits_term(call.store, call.sort, value))
            }
            Meaning::Test(op, swapped, negated) | Meaning::IntTest(op, swapped, negated) => {
                let [a, b] = match meaning {
                    Meaning::Test(..) => self.alike(call)?,
                    _ => self.integers(call, 0)?,
                };
                let args = if swapped { [b, a] } else { [a, b] };
                let mut value = self.values.apply(op, 1, &args);
                if negated {
                    value = self.values.not(value);
                }
                Ok(self.bool_term(call.store, call.sort, value))
            }
            Meaning::IntMath(op) => {
                let mut more = 1;
                if matches!(op, Op::Mul) {
                    let [a, _] = self.integers(call, 0)?;
                    more = self.values.width(a);
                }
                let args = self.integers(call, more)?;
                let value = self.values.apply(op, self.values.width(args[0]), &args);
                Ok(self.int_term(call.store, call.sort, value))
            }
            Meaning::Boolean(op) => {
                let args = [self.argument(call, 0)?, self.argument(call, 1)?];
                let value = self.values.apply(op, 1, &args);
                Ok(self.bool_term(call.store, call.sort, value))
            }
        }
    }

    fn require_other_than_zero(&mut self, call: &mut Call, value: ValueId) -> Result<(), Problem> {
        let zero = self.values.small(self.values.width(value), 0);
        let is_zero = self.values.equal(value, zero);
        let has_result = self.values.not(is_zero);
        self.require(call, has_result)
    }

    fn shift(&mut self, name: &str, call: &mut Call) -> Outcome {
        let (value, by) = (self.argument(call, 0)?, self.argument(call, 1)?);
        let op = match name {
            "shl" => Op::Shl,
            "lshr" => Op::Lshr,
            _ => Op::Ashr,
        };
        let value = self.values.apply(op, self.values.width(value), &[value, by]);
        Ok(self.bits_term(call.store, call.sort, value))
    }

    /// Operations that change the width, and those on one value.
    fn reshape(&mut self, name: &str, call: &mut Call) -> Outcome {
        let value = self.argument(call, 0)?;
        let own = self.values.width(value);
        let result = match name {
            "not" => self.values.not(value),
            "neg" => {
                let zero = self.values.small(own, 0);
                self.values.minus(zero, value)
            }
            "concat" => {
                let low = self.argument(call, 1)?;
                check_width(own + self.values.width(low))?;
                self.values.join(&[value, low])
            }
            "slice" => {
                let (low, width) = (number(call, 1)?, width(call, 2)?);
                if low.checked_add(width).is_none_or(|end| end > own) {
                    return Err(Problem::Undefined);
                }
                self.values.part(value, low, width)
            }
            _ => {
                let width = width(call, 1)?;
                if if name == "truncate" { width > own } else { width < own } {
                    return Err(Problem::Undefined);
                }
                match name {
                    "sext" => self.values.resize_signed(value, width),
                    _ => self.values.resize(value, width),
                }
            }
        };
        Ok(self.bits_term(call.store, call.sort, result))
    }

    /// Between integers, Booleans and bits.
    fn convert(&mut self, name: &str, call: &mut Call) -> Outcome {
        if name == "bits" {
            let (value, width) = (self.integer(call.store, call.args[0])?, width(call, 1)?);
            let value = self.values.resize_signed(value, width);
            return Ok(self.bits_term(call.store, call.sort, value));
        }
        if name == "pick" {
            let args = [0, 1, 2].map(|index| self.argument(call, index));
            let [condition, a, b] = [args[0]?, args[1]?, args[2]?];
            if self.values.width(a) != self.values.width(b) {
                return Err(Problem::Undefined);
            }
            let value = self.values.if_else(condition, a, b);
            return Ok(self.bits_term(call.store, call.sort, value));
        }
        let mut value = self.argument(call, 0)?;
        let width = self.values.width(value);
        if name == "width" {
            return Ok(call.store.small_int(width.into()));
        }
        if name == "unsigned" {
            value = self.values.resize(value, width + 1);
        }
        Ok(self.int_term(call.store, call.sort, value))
    }

    /// Whether two terms are equal, as a condition on the unknown values in them.
    pub fn same(&mut self, store: &Store, a: TermId, b: TermId) -> Result<ValueId, Problem> {
        if a == b || !store.may_be_equal(a, b) {
            return Ok(self.values.bool(a == b));
        }
        if let (Ok(a), Ok(b)) = (self.value(store, a), self.value(store, b)) {
            return Ok(match self.values.width(a) == self.values.width(b) {
                true => self.values.equal(a, b),
                false => self.values.bool(false),
            });
        }
        if let (Ok(a), Ok(b)) = (self.integer(store, a), self.integer(store, b)) {
            let width = self.values.width(a).max(self.values.width(b));
            let [a, b] = [a, b].map(|value| self.values.resize_signed(value, width));
            return Ok(self.values.equal(a, b));
        }
        let (parts, others) = match (store.view(a), store.view(b)) {
            (View::App { args, .. }, View::App { args: others, .. }) => (args, others),
            (View::List { items, .. }, View::List { items: others, .. }) => (items, others),
            _ => return Err(Problem::Unknown),
        };
        let mut all = self.values.bool(true);
        for (&a, &b) in parts.iter().zip(others) {
            let same = self.same(store, a, b)?;
            all = self.values.and(all, same);
        }
        Ok(all)
    }
}
