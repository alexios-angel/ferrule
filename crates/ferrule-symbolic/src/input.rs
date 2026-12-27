//! Concrete inputs: what a value is for one of them.

use crate::op::ones;
use crate::value::{Node, ValueId, Values};
use num_bigint::BigUint;
use std::collections::HashMap;
use std::sync::Arc;

/// An input. What it doesn't mention is 0, or comes from the seed.
#[derive(Clone, Default, Debug)]
pub struct Input {
    /// The arguments and registers, by their names.
    pub values: HashMap<Arc<str>, BigUint>,
    /// The bytes of each memory by their address.
    pub bytes: HashMap<Arc<str>, HashMap<BigUint, u8>>,
    /// Fills in what isn't mentioned, always in the same way for the same number.
    pub seed: Option<u64>,
    /// What was worked out for it so far.
    known: HashMap<ValueId, BigUint>,
}

impl Input {
    /// An input whose values and bytes all come from a number.
    pub fn from_seed(seed: u64) -> Input {
        Input { seed: Some(seed), ..Input::default() }
    }

    fn value(&self, name: &Arc<str>, width: u32) -> BigUint {
        match (self.values.get(name), self.seed) {
            (Some(value), _) => value & ones(width),
            (None, Some(seed)) => {
                let random = mix(seed, name.as_bytes());
                match width {
                    // Random bits seldom make two floats that are close enough to each other for
                    // rounding to matter.
                    32 | 64 if seed % 8 == 7 => near_one(random, width),
                    _ => likely_mistake(random, width),
                }
            }
            (None, None) => BigUint::ZERO,
        }
    }

    /// The byte at an address of one of the memories.
    pub fn byte(&self, memory: &str, address: &BigUint) -> u8 {
        let known = self.bytes.get(memory).and_then(|bytes| bytes.get(address));
        match (known, self.seed) {
            (Some(&byte), _) => byte,
            (None, Some(seed)) => {
                let place = [memory.as_bytes(), &address.to_bytes_le()].concat();
                mix(seed, &place).to_le_bytes()[0]
            }
            (None, None) => 0,
        }
    }
}

/// Numbers that look random, but are the same on every machine.
fn mix(seed: u64, bytes: &[u8]) -> u64 {
    let mut state = seed ^ 0x9e37_79b9_7f4a_7c15;
    for &byte in bytes {
        state = (state ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    state = (state ^ (state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    state = (state ^ (state >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    state ^ (state >> 31)
}

/// A float of 32 or 64 bits that is neither large nor small.
fn near_one(random: u64, width: u32) -> BigUint {
    let (bias, digits) = if width == 32 { (127, 23) } else { (1023, 52) };
    let exponent = bias - 4 + (random & 7);
    let fraction = mix(random, b"fraction") >> (64 - digits);
    BigUint::from((random >> 40 & 1) << (width - 1) | exponent << digits | fraction)
}

/// Every other number is one at which code often goes wrong: the smallest and largest ones, those
/// next to them, and small ones.
fn likely_mistake(random: u64, width: u32) -> BigUint {
    let sign = BigUint::from(1u32) << (width - 1);
    let small = BigUint::from(random >> 32 & 15);
    let number = match random % 16 {
        0 => sign,
        1 => sign - 1u32,
        2 => ones(width),
        3 => ones(width) - (small & ones(width)),
        4 | 5 => small,
        6 => BigUint::from(1u32) << ((random >> 32 & 0xffff) % u64::from(width)),
        7 => sign + small,
        _ => {
            let words = (0..width.div_ceil(32)).map(|word| {
                let bits = mix(random, &word.to_le_bytes());
                u32::try_from(bits >> 32).expect("half of it is left")
            });
            BigUint::new(words.collect())
        }
    };
    number & ones(width)
}

impl Values {
    /// What a value is for this input.
    pub fn evaluate(&mut self, value: ValueId, input: &mut Input) -> BigUint {
        // The parts of a value have smaller numbers, but only some of those are parts of it.
        let mut open = vec![value];
        while let Some(&next) = open.last() {
            if input.known.contains_key(&next) {
                open.pop();
                continue;
            }
            let missing: Vec<ValueId> = self
                .parts_of(next)
                .iter()
                .copied()
                .filter(|part| !input.known.contains_key(part))
                .collect();
            if missing.is_empty() {
                let result = self.evaluate_one(next, input);
                input.known.insert(next, result);
                open.pop();
            }
            open.extend(missing);
        }
        input.known[&value].clone()
    }

    /// Whether a condition holds for this input.
    pub fn holds(&mut self, condition: ValueId, input: &mut Input) -> bool {
        self.evaluate(condition, input).bit(0)
    }

    /// The values that a value was made from directly.
    pub fn parts_of(&self, value: ValueId) -> &[ValueId] {
        match self.node(value) {
            Node::Op(_, args) => args,
            Node::Byte(_, address) => std::slice::from_ref(address),
            Node::Number(_) | Node::Input(_) => &[],
        }
    }

    fn evaluate_one(&mut self, value: ValueId, input: &Input) -> BigUint {
        let width = self.width(value);
        match self.node(value) {
            Node::Number(number) => number.clone(),
            Node::Input(name) => input.value(name, width),
            Node::Byte(memory, address) => input.byte(memory, &input.known[address]).into(),
            Node::Op(op, args) => {
                let args: Vec<(BigUint, u32)> =
                    args.iter().map(|&arg| (input.known[&arg].clone(), self.width(arg))).collect();
                let op = *op;
                // The table has no result where the definition never asks for one.
                self.compute(op, width, &args).unwrap_or_default()
            }
        }
    }

    /// Puts one value in the place of another, everywhere inside.
    pub fn replace(
        &mut self,
        value: ValueId,
        old: ValueId,
        new: ValueId,
        done: &mut HashMap<ValueId, ValueId>,
    ) -> ValueId {
        if value == old {
            return new;
        }
        if let Some(&result) = done.get(&value) {
            return result;
        }
        let result = stacker::maybe_grow(1 << 16, 1 << 20, || match self.node(value).clone() {
            Node::Number(_) | Node::Input(_) => value,
            Node::Byte(memory, address) => {
                let address = self.replace(address, old, new, done);
                self.byte(&memory, address)
            }
            Node::Op(op, args) => {
                let changed: Vec<ValueId> =
                    args.iter().map(|&arg| self.replace(arg, old, new, done)).collect();
                match changed[..] == args[..] {
                    true => value,
                    false => self.apply_many(op, self.width(value), &changed),
                }
            }
        });
        done.insert(value, result);
        result
    }

    /// Like [`Values::apply`], for an operation that may have more than two arguments inside.
    fn apply_many(&mut self, op: crate::op::Op, width: u32, args: &[ValueId]) -> ValueId {
        if op == crate::op::Op::And && args.len() > 2 {
            let all = args.iter().copied().reduce(|a, b| self.apply(op, width, &[a, b]));
            return all.expect("it has arguments");
        }
        self.apply(op, width, args)
    }
}
