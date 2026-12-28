//! The built-in operations on values that aren't known.
//!
//! In a term, such a value is an unknown whose name is a handle: a letter and a number. The letter
//! says how to read the value: `v` for bits, `b` for a Boolean, `i` for an integer, which is a value
//! with a sign that has enough bits, and `m` for a memory.

mod memory;
mod operations;
mod rules;
pub(crate) mod tables;

pub use rules::Rules;
pub(crate) use rules::{Bindings, Rule};

use crate::memory::{Aliasing, Chunk, Memory, Obstacle, Place, Start};
use crate::value::{ValueId, Values};
use ferrule_builtins::{Call, Outcome, Problem};
use ferrule_engine::Unknowns;
use ferrule_term::{SortId, Store, TermId, View};
use num_bigint::BigInt;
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
