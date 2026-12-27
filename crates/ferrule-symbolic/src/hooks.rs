//! The built-in operations on values that aren't known.
//!
//! In a term, such a value is an unknown whose name is a handle: a letter and a number. The letter
//! says how to read the value: `v` for bits, `b` for a Boolean, `i` for an integer, which is a value
//! with a sign that has enough bits, and `m` for a memory.

use crate::memory::{Aliasing, Chunk, Memory, Obstacle, Place, Start};
use crate::op::Op;
use crate::rules::Rules;
use crate::value::{ValueId, Values};
use ferrule_builtins::{Builtin, Call, Outcome, Problem};
use ferrule_engine::Unknowns;
use ferrule_term::{SortId, Store, TermId, View};
use num_bigint::{BigInt, BigUint};
use std::collections::HashMap;
use std::sync::Arc;

/// Wider values aren't built, as in the table of built-in operations.
const WIDEST: u32 = 1 << 16;

/// Everything that the operations of one question share.
#[derive(Default)]
pub struct Context {
    /// All values of the question.
    pub values: Values,
    memories: Vec<Memory>,
    by_memory: HashMap<Memory, usize>,
    /// What is known in the run that goes on at the moment.
    pub aliasing: Aliasing,
    /// What the current run has read or written in a memory that others can see.
    pub accesses: Vec<Access>,
    /// The same for a step that isn't complete.
    pending: Vec<Access>,
    /// The simplification rules of the program that is worked on.
    pub rules: Rules,
}

/// Some bytes that were read or written.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Access {
    /// The memory, by the name of its start. There is another one after each call.
    pub memory: Arc<str>,
    /// Whether it happens. `None` if it always does.
    pub when: Option<ValueId>,
    /// The bytes that it reads or writes.
    pub place: Place,
    /// Whether it writes them.
    pub is_write: bool,
}

/// Handles.
impl Context {
    /// Starts without any values.
    pub fn new(rules: Rules) -> Context {
        Context { rules, ..Context::default() }
    }

    /// Forgets what a step has read and written that wasn't completed.
    pub fn forget_step(&mut self) {
        self.pending.clear();
    }

    /// The memory that a term stands for.
    pub fn memory(&self, index: usize) -> &Memory {
        &self.memories[index]
    }

    /// The number under which a term can stand for a memory.
    pub fn memory_index(&mut self, memory: Memory) -> usize {
        if let Some(&index) = self.by_memory.get(&memory) {
            return index;
        }
        self.memories.push(memory.clone());
        self.by_memory.insert(memory, self.memories.len() - 1);
        self.memories.len() - 1
    }

    /// The term for a memory.
    pub fn memory_term(store: &mut Store, sort: SortId, index: usize) -> TermId {
        store.unknown(sort, &format!("m{index}"), 0)
    }

    /// The term for a value that is read as a machine integer.
    pub fn bits_term(&self, store: &mut Store, sort: SortId, value: ValueId) -> TermId {
        let width = self.values.width(value);
        match self.values.as_number(value) {
            Some(number) => store.bits(width, number),
            None => store.unknown(sort, &format!("v{}", value.0), width),
        }
    }

    /// The term for a Boolean.
    pub fn bool_term(&self, store: &mut Store, sort: SortId, value: ValueId) -> TermId {
        match self.values.as_number(value) {
            Some(number) => TermId::from_bool(number.bit(0)),
            None => store.unknown(sort, &format!("b{}", value.0), 0),
        }
    }

    /// The term for an integer, whose value has a sign.
    pub fn int_term(&self, store: &mut Store, sort: SortId, value: ValueId) -> TermId {
        match self.values.as_number(value) {
            Some(number) => store.int(&crate::op::signed((number, self.values.width(value)))),
            None => store.unknown(sort, &format!("i{}", value.0), 0),
        }
    }
}

/// The letter and the number of a handle.
pub fn handle(store: &Store, term: TermId) -> Option<(char, u32)> {
    let View::Unknown { name, .. } = store.view(term) else { return None };
    let View::String(name) = store.view(name) else { return None };
    let letter = name.chars().next()?;
    Some((letter, name.get(letter.len_utf8()..)?.parse().ok()?))
}

/// Arguments.
impl Context {
    /// A machine integer or a Boolean.
    pub fn value(&mut self, store: &Store, term: TermId) -> Result<ValueId, Problem> {
        match store.view(term) {
            View::Bits(bits) => Ok(self.values.number(bits.width, &bits.unsigned())),
            View::Bool(value) => Ok(self.values.bool(value)),
            _ => match handle(store, term) {
                Some(('v' | 'b', value)) => Ok(ValueId(value)),
                _ => Err(Problem::Unknown),
            },
        }
    }

    fn argument(&mut self, call: &Call, index: usize) -> Result<ValueId, Problem> {
        self.value(call.store, call.args[index])
    }

    /// An integer, as a value with a sign.
    fn integer(&mut self, store: &Store, term: TermId) -> Result<ValueId, Problem> {
        match store.view(term) {
            View::Int(number) => {
                let number = number.to_big().into_owned();
                let width = u32::try_from(number.bits() + 1).map_err(|_| Problem::TooLarge)?;
                check_width(width)?;
                Ok(self.values.number(width, &crate::op::wrap(&number, width)))
            }
            _ => match handle(store, term) {
                Some(('i', value)) => Ok(ValueId(value)),
                _ => Err(Problem::Unknown),
            },
        }
    }

    /// Two integers with the same number of bits, and so many bits more than they need.
    fn integers(&mut self, call: &Call, more: u32) -> Result<[ValueId; 2], Problem> {
        let mut both = [0, 1];
        let a = self.integer(call.store, call.args[0])?;
        let b = self.integer(call.store, call.args[1])?;
        let width = self.values.width(a).max(self.values.width(b)) + more;
        check_width(width)?;
        both[0] = self.values.resize_signed(a, width).0;
        both[1] = self.values.resize_signed(b, width).0;
        Ok(both.map(ValueId))
    }

    /// Two machine integers, which must have the same width.
    fn alike(&mut self, call: &Call) -> Result<[ValueId; 2], Problem> {
        let (a, b) = (self.argument(call, 0)?, self.argument(call, 1)?);
        if self.values.width(a) != self.values.width(b) {
            return Err(Problem::Undefined);
        }
        Ok([a, b])
    }

    /// The memory that a term stands for.
    pub fn memory_of(
        &mut self,
        store: &Store,
        names: &[String],
        term: TermId,
    ) -> Result<Memory, Problem> {
        if let Some(('m', index)) = handle(store, term) {
            return Ok(self.memories[index as usize].clone());
        }
        let View::App { symbol, args } = store.view(term) else { return Err(Problem::Unknown) };
        match (names[symbol.0 as usize].as_str(), args) {
            ("filled", &[byte]) => match store.view(byte) {
                View::Bits(byte) => {
                    let byte = u8::try_from(byte.unsigned()).map_err(|_| Problem::Undefined)?;
                    Ok(Memory::new(Start::Filled(byte)))
                }
                _ => Err(Problem::Unknown),
            },
            ("memory", &[below, written]) => {
                let below = self.memory_of(store, names, below)?;
                self.write_all(store, below, written)
            }
            (_, []) => Ok(Memory::new(Start::Nothing)),
            _ => Err(Problem::Unknown),
        }
    }

    /// Writes the bytes of a map from addresses to bytes.
    fn write_all(
        &mut self,
        store: &Store,
        mut memory: Memory,
        written: TermId,
    ) -> Result<Memory, Problem> {
        let View::Map(map) = store.view(written) else { return Err(Problem::Unknown) };
        for (address, byte) in store.entries(map) {
            let (address, value) = (self.value(store, address)?, self.value(store, byte)?);
            let place = Place::new(&mut self.values, address, 1);
            let chunk = Chunk { place, value, big: false };
            memory = memory
                .store(&mut self.values, &mut self.aliasing, chunk)
                .map_err(|_| Problem::Unknown)?;
        }
        Ok(memory)
    }

    /// Fails unless a condition holds. If it isn't decided, the run has to split.
    fn require(&mut self, call: &mut Call, condition: ValueId) -> Result<(), Problem> {
        match self.aliasing.decided(&self.values, condition) {
            Some(true) => Ok(()),
            Some(false) => Err(Problem::Undefined),
            None => Err(self.depends(call, condition)),
        }
    }

    fn depends(&self, call: &mut Call, condition: ValueId) -> Problem {
        Problem::Depends(self.bool_term(call.store, call.sort, condition))
    }

    fn obstacle(&self, call: &mut Call, obstacle: Obstacle) -> Problem {
        match obstacle {
            Obstacle::Depends(condition) => self.depends(call, condition),
            Obstacle::Empty | Obstacle::Unclear => Problem::Unknown,
        }
    }
}

fn check_width(width: u32) -> Result<(), Problem> {
    if width > WIDEST { Err(Problem::TooLarge) } else { Ok(()) }
}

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

    /// An operation that is only known by its results for numbers. The same arguments give the same
    /// result, and nothing else is said about it here.
    fn in_table(&mut self, hook: &str, call: &mut Call) -> Outcome {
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
        let most = self.values.number(width, &crate::op::ones(width));
        Some((self.values.equal(exponent, most), low))
    }

    fn kind_of_float(&mut self, hook: &str, call: &mut Call) -> Outcome {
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

/// Memory.
impl Context {
    /// The memory after a call. Nothing is known of it, except for the function's own stack frame
    /// if that is private and the called function hasn't got an address in it.
    fn exchange(&mut self, call: &mut Call) -> Outcome {
        let old = self.memory_of(call.store, call.names, call.args[0])?;
        let mut new = self.memory_of(call.store, call.names, call.args[1])?;
        let mut given = Vec::new();
        for argument in call.store.parts(call.args[2]) {
            given.push(self.value(call.store, argument)?);
        }
        new.exchange(&old, &mut self.values, &mut self.aliasing, given)
            .map_err(|obstacle| self.obstacle(call, obstacle))?;
        let index = self.memory_index(new);
        Ok(Context::memory_term(call.store, call.sort, index))
    }

    fn with_memory(&mut self, name: &str, call: &mut Call) -> Outcome {
        if name == "exchange" {
            return self.exchange(call);
        }
        let memory = self.memory_of(call.store, call.names, call.args[0])?;
        let address = self.argument(call, 1)?;
        if name == "load" {
            let (width, big) = (width(call, 2)?, known_bool(call, 3)?);
            if !width.is_multiple_of(8) {
                return Err(Problem::Undefined);
            }
            let place = Place::new(&mut self.values, address, width / 8);
            let value = memory
                .load(&mut self.values, &mut self.aliasing, place, big)
                .map_err(|obstacle| self.obstacle(call, obstacle))?;
            self.note(&memory, place, false);
            return Ok(self.bits_term(call.store, call.sort, value));
        }
        let (value, big) = match name {
            "store" => (self.argument(call, 2)?, known_bool(call, 3)?),
            _ => match call.store.view(call.args[2]) {
                View::Bytes([]) => return Ok(call.args[0]),
                View::Bytes(bytes) => {
                    let width = u32::try_from(8 * bytes.len()).map_err(|_| Problem::TooLarge)?;
                    (self.values.number(width, &BigUint::from_bytes_be(bytes)), true)
                }
                _ => return Err(Problem::Unknown),
            },
        };
        let width = self.values.width(value);
        if !width.is_multiple_of(8) {
            return Err(Problem::Undefined);
        }
        let place = Place::new(&mut self.values, address, width / 8);
        let written = memory
            .store(&mut self.values, &mut self.aliasing, Chunk { place, value, big })
            .map_err(|obstacle| self.obstacle(call, obstacle))?;
        self.note(&memory, place, true);
        let index = self.memory_index(written);
        Ok(Context::memory_term(call.store, call.sort, index))
    }

    fn note(&mut self, memory: &Memory, place: Place, is_write: bool) {
        if let Start::Input(name) = &memory.start
            && name.starts_with(crate::run::MEMORY)
        {
            let memory = Arc::clone(name);
            self.pending.push(Access { memory, when: None, place, is_write });
        }
    }
}

fn number(call: &Call, index: usize) -> Result<u32, Problem> {
    match call.store.view(call.args[index]) {
        View::Int(number) => {
            let number: &BigInt = &number.to_big();
            u32::try_from(number).map_err(|_| Problem::Undefined)
        }
        _ => Err(Problem::Unknown),
    }
}

fn width(call: &Call, index: usize) -> Result<u32, Problem> {
    match number(call, index)? {
        width if (1..=WIDEST).contains(&width) => Ok(width),
        _ => Err(Problem::Undefined),
    }
}

fn known_bool(call: &Call, index: usize) -> Result<bool, Problem> {
    match call.store.view(call.args[index]) {
        View::Bool(value) => Ok(value),
        _ => Err(Problem::Unknown),
    }
}

impl Unknowns for Context {
    fn apply(&mut self, hook: &'static str, call: &mut Call) -> Outcome {
        self.compute_with_rules(hook, call)
    }

    fn stepped(&mut self) {
        self.accesses.append(&mut self.pending);
    }

    fn decide(&mut self, store: &Store, condition: TermId) -> Option<bool> {
        let (_, value) = handle(store, condition).filter(|&(letter, _)| letter == 'b')?;
        self.aliasing.decided(&self.values, ValueId(value))
    }
}
