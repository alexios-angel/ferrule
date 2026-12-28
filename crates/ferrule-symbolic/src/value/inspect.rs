//! What can be read off a value without changing anything.

use super::{Node, ValueId, Values};
use crate::op::{Op, ones};
use num_bigint::BigUint;
use std::collections::HashSet;

impl Values {
    /// Whether one value is somewhere inside another.
    pub fn contains(&self, value: ValueId, part: ValueId) -> bool {
        self.inside(&[value]).any(|own| own == part)
    }

    /// Whether a value depends on an input, or a byte of a memory, that has this text in its name.
    pub fn mentions(&self, value: ValueId, text: &str) -> bool {
        self.inside(&[value]).any(|part| match self.node(part) {
            Node::Input(name) | Node::Byte(name, _) => name.contains(text),
            _ => false,
        })
    }

    /// The unknown values in some others that have this text in their name.
    pub fn unknowns_with(&self, all: &[ValueId], text: &str) -> Vec<ValueId> {
        let has_text =
            |part: &ValueId| matches!(self.node(*part), Node::Input(name) if name.contains(text));
        self.inside(all).filter(has_text).collect()
    }

    /// The two sides of every comparison inside some conditions.
    pub fn comparisons(&self, conditions: &[ValueId]) -> Vec<[ValueId; 2]> {
        let sides = |part| match self.node(part) {
            Node::Op(Op::Eq | Op::Ult | Op::Slt, args) => Some([args[0], args[1]]),
            _ => None,
        };
        self.inside(conditions).filter_map(sides).collect()
    }

    /// Some values and all their parts, each of them once.
    fn inside(&self, values: &[ValueId]) -> impl Iterator<Item = ValueId> {
        let mut open = values.to_vec();
        let mut seen: HashSet<ValueId> = values.iter().copied().collect();
        std::iter::from_fn(move || {
            let next = open.pop()?;
            open.extend(self.parts_of(next).iter().copied().filter(|&part| seen.insert(part)));
            Some(next)
        })
    }

    /// Whether two values depend on the same input.
    pub fn share_unknowns(&self, a: ValueId, b: ValueId) -> bool {
        let own = self.unknowns_of(b);
        self.unknowns_of(a).iter().any(|unknown| own.contains(unknown))
    }

    /// The inputs that a value is made of. A byte of a memory is one, wherever it is.
    fn unknowns_of(&self, value: ValueId) -> HashSet<ValueId> {
        let mut open = vec![value];
        let mut seen = HashSet::new();
        while let Some(next) = open.pop() {
            if seen.insert(next) && matches!(self.node(next), Node::Op(..)) {
                open.extend(self.parts_of(next));
            }
        }
        seen.retain(|&value| matches!(self.node(value), Node::Input(_) | Node::Byte(..)));
        seen
    }

    pub(super) fn is_number(&self, value: ValueId, number: u32) -> bool {
        self.as_number(value).is_some_and(|own| *own == BigUint::from(number))
    }

    pub(super) fn is_ones(&self, value: ValueId) -> bool {
        self.as_number(value).is_some_and(|own| *own == ones(self.width(value)))
    }

    /// The arguments, if the value was made by this operation.
    pub(crate) fn args_of(&self, value: ValueId, op: Op) -> Option<&[ValueId]> {
        match self.node(value) {
            Node::Op(own, args) if *own == op => Some(args),
            _ => None,
        }
    }

    /// A choice between two numbers, as the condition and both.
    pub(super) fn choice_of_numbers(&self, value: ValueId) -> Option<[ValueId; 3]> {
        let args = <[ValueId; 3]>::try_from(self.args_of(value, Op::Ite)?).ok()?;
        let known = args[1..].iter().all(|&side| self.as_number(side).is_some());
        known.then_some(args)
    }

    /// How many bits at the front are certainly 0.
    pub(crate) fn leading_zeros(&self, value: ValueId) -> u32 {
        let of_number = |value: ValueId| {
            let bits = self.as_number(value).map(BigUint::bits)?;
            Some(self.width(value) - u32::try_from(bits).expect("it has at most the width"))
        };
        let front = self.args_of(value, Op::Concat).map_or(value, |parts| parts[0]);
        of_number(front).unwrap_or(0)
    }
}
