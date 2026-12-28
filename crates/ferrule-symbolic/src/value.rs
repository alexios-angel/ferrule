//! Machine values that aren't known, each of them stored once.
//!
//! The functions that build a value simplify it. Whatever they give is equal to what was asked for,
//! for every input. If two values have the same normal form, both get the same number.

mod arithmetic;
mod conditions;
mod division;
mod form;
mod input;
mod inspect;
mod parts;

pub use input::Input;

use crate::op::{Known, Op, compute, ones, signed, wrap};
use ferrule_builtins::Call;
use ferrule_term::{SortId, Store, TermId, View};
use form::{Joined, Polynomial};
use num_bigint::{BigInt, BigUint};
use std::collections::HashMap;
use std::sync::Arc;

/// The number of a value in [`Values`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ValueId(pub u32);

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Node {
    Number(BigUint),
    /// An input.
    Input(Arc<str>),
    /// The byte that a memory has at an address at the start.
    Byte(Arc<str>, ValueId),
    Op(Op, Box<[ValueId]>),
}

struct Value {
    width: u32,
    node: Node,
    polynomial: Arc<Polynomial>,
    joined: Arc<Joined>,
}

/// All values of one question.
#[derive(Default)]
pub struct Values {
    values: Vec<Value>,
    /// What each request has given.
    made: HashMap<(u32, Node), ValueId>,
    /// Values by how they are written, before any simplification.
    plain: HashMap<(u32, Node), ValueId>,
    by_form: HashMap<Arc<Polynomial>, ValueId>,
    /// Where the operations of the table find their arguments.
    scratch: Store,
}

/// Every sort is the same to the operations that are used here.
const SORT: SortId = SortId(0);

impl Values {
    pub(crate) fn node(&self, value: ValueId) -> &Node {
        &self.values[value.0 as usize].node
    }

    /// How many bits a value has.
    pub fn width(&self, value: ValueId) -> u32 {
        self.values[value.0 as usize].width
    }

    pub(crate) fn polynomial(&self, value: ValueId) -> &Arc<Polynomial> {
        &self.values[value.0 as usize].polynomial
    }

    /// The number that a value is, if it is known.
    pub fn as_number(&self, value: ValueId) -> Option<&BigUint> {
        match self.node(value) {
            Node::Number(number) => Some(number),
            _ => None,
        }
    }

    /// The number that a value is, if it is known, read with a sign.
    pub fn signed(&self, value: ValueId) -> Option<BigInt> {
        self.as_number(value).map(|number| signed((number, self.width(value))))
    }

    /// Every value that was made so far.
    pub fn all(&self) -> impl Iterator<Item = ValueId> + use<> {
        (0..u32::try_from(self.values.len()).expect("they have numbers")).map(ValueId)
    }

    /// A number.
    pub fn number(&mut self, width: u32, number: &BigUint) -> ValueId {
        let node = Node::Number(number & ones(width));
        let polynomial = Polynomial::number(width, number);
        self.add(width, node, Some(polynomial), None)
    }

    /// A small number.
    pub fn small(&mut self, width: u32, number: u64) -> ValueId {
        self.number(width, &number.into())
    }

    /// A number that can be negative.
    pub fn signed_number(&mut self, width: u32, number: &BigInt) -> ValueId {
        self.number(width, &wrap(number, width))
    }

    /// One bit that is 1 for true.
    pub fn bool(&mut self, value: bool) -> ValueId {
        self.small(1, value.into())
    }

    /// An unknown value.
    pub fn input(&mut self, name: &str, width: u32) -> ValueId {
        self.add(width, Node::Input(name.into()), None, None)
    }

    /// An unknown byte of a memory.
    pub fn byte(&mut self, memory: &Arc<str>, address: ValueId) -> ValueId {
        self.add(8, Node::Byte(Arc::clone(memory), address), None, None)
    }

    /// Stores a value, unless one with the same normal form is there already.
    fn add(
        &mut self,
        width: u32,
        node: Node,
        polynomial: Option<Polynomial>,
        joined: Option<Joined>,
    ) -> ValueId {
        let request = (width, node);
        if let Some(&value) = self.plain.get(&request) {
            return value;
        }
        let id = ValueId(u32::try_from(self.values.len()).expect("the memory limit comes first"));
        let polynomial = Arc::new(polynomial.unwrap_or_else(|| Polynomial::atom(width, id)));
        if let Some(&value) = self.by_form.get(&polynomial) {
            self.plain.insert(request, value);
            return value;
        }
        let joined = Arc::new(joined.unwrap_or_else(|| match &request.1 {
            Node::Number(number) if *number == BigUint::ZERO => Joined(Default::default()),
            Node::Number(number) if *number == ones(width) => Joined::ones(),
            _ => Joined::value(id),
        }));
        self.by_form.insert(Arc::clone(&polynomial), id);
        self.values.push(Value { width, node: request.1.clone(), polynomial, joined });
        self.plain.insert(request, id);
        id
    }

    /// Applies an operation.
    pub(crate) fn apply(&mut self, op: Op, width: u32, args: &[ValueId]) -> ValueId {
        let request = (width, Node::Op(op, args.into()));
        if let Some(&value) = self.made.get(&request) {
            return value;
        }
        // Simplifying goes from a value to its parts, and those can be nested deeply.
        let value = stacker::maybe_grow(1 << 16, 1 << 20, || self.simplify(op, width, args));
        self.made.insert(request, value);
        value
    }

    fn simplify(&mut self, op: Op, width: u32, args: &[ValueId]) -> ValueId {
        if let Some(number) = self.all_known(op, width, args) {
            return self.number(width, &number);
        }
        match op {
            Op::Add | Op::Mul | Op::And | Op::Or | Op::Xor | Op::Not => {
                self.arithmetic(op, width, args)
            }
            Op::Shl | Op::Lshr | Op::Ashr => self.shift(op, width, args[0], args[1]),
            Op::Eq | Op::Ult | Op::Slt => self.compare(op, args[0], args[1]),
            Op::Slice(low) => self.slice(width, args[0], low),
            Op::Concat => self.concat(width, args),
            Op::Sext => self.extend_sign(width, args[0]),
            Op::Ite => self.choose(width, args[0], args[1], args[2]),
            Op::Udiv | Op::Urem => self.divide(op, width, args[0], args[1]),
            Op::Sdiv => self.divide_signed(args[0], args[1]),
            Op::Srem => self.remainder(op, Op::Sdiv, width, args[0], args[1]),
            _ => self.keep(op, width, args),
        }
    }

    /// The value as it is, without a normal form of its own.
    pub(crate) fn keep(&mut self, op: Op, width: u32, args: &[ValueId]) -> ValueId {
        self.add(width, Node::Op(op, args.into()), None, None)
    }

    fn all_known(&mut self, op: Op, width: u32, args: &[ValueId]) -> Option<BigUint> {
        let known: Option<Vec<(BigUint, u32)>> =
            args.iter().map(|&arg| Some((self.as_number(arg)?.clone(), self.width(arg)))).collect();
        self.compute(op, width, &known?)
    }
}

/// Numbers.
impl Values {
    /// Computes an operation on numbers. `None` if the table has no result for them.
    pub(crate) fn compute(
        &mut self,
        op: Op,
        width: u32,
        args: &[(BigUint, u32)],
    ) -> Option<BigUint> {
        let Op::Table { builtin, integer, number } = op else {
            let args: Vec<Known> = args.iter().map(|(value, width)| (value, *width)).collect();
            return Some(compute(op, width, &args));
        };
        if self.scratch.len() > 1 << 16 {
            self.scratch = Store::new();
        }
        let store = &mut self.scratch;
        let term = |(index, (value, width)): (usize, &(BigUint, u32))| match index {
            0 if integer => store.int(&signed((value, *width))),
            _ => store.bits(*width, value),
        };
        let mut terms: Vec<TermId> = args.iter().enumerate().map(term).collect();
        terms.extend(number.map(|number| store.small_int(number.into())));
        let mut call = Call { store, args: &terms, sort: SORT, width: 0, names: &[] };
        let result = (builtin.run)(&mut call).ok()?;
        match self.scratch.view(result) {
            View::Bits(bits) => Some(bits.unsigned()),
            View::Bool(value) => Some(BigUint::from(u32::from(value))),
            View::Int(value) => Some(wrap(&value.to_big(), width)),
            _ => None,
        }
    }
}

/// Short names for the operations that the rules below use.
impl Values {
    /// The sum.
    pub fn plus(&mut self, a: ValueId, b: ValueId) -> ValueId {
        self.apply(Op::Add, self.width(a), &[a, b])
    }

    /// The difference.
    pub fn minus(&mut self, a: ValueId, b: ValueId) -> ValueId {
        let width = self.width(a);
        let factor = self.number(width, &ones(width));
        let negative = self.apply(Op::Mul, width, &[factor, b]);
        self.plus(a, negative)
    }

    /// The product.
    pub fn times(&mut self, a: ValueId, b: ValueId) -> ValueId {
        self.apply(Op::Mul, self.width(a), &[a, b])
    }

    /// All bits turned round.
    pub fn not(&mut self, a: ValueId) -> ValueId {
        self.apply(Op::Not, self.width(a), &[a])
    }

    /// The bits that are 1 in both.
    pub fn and(&mut self, a: ValueId, b: ValueId) -> ValueId {
        self.apply(Op::And, self.width(a), &[a, b])
    }

    /// The bits that are 1 in one of them.
    pub fn or(&mut self, a: ValueId, b: ValueId) -> ValueId {
        self.apply(Op::Or, self.width(a), &[a, b])
    }

    /// Whether two values are equal.
    pub fn equal(&mut self, a: ValueId, b: ValueId) -> ValueId {
        self.apply(Op::Eq, 1, &[a, b])
    }

    /// Whether the first one is smaller, if both are read without a sign.
    pub fn below(&mut self, a: ValueId, b: ValueId) -> ValueId {
        self.apply(Op::Ult, 1, &[a, b])
    }

    /// The same for numbers with a sign.
    pub fn below_signed(&mut self, a: ValueId, b: ValueId) -> ValueId {
        self.apply(Op::Slt, 1, &[a, b])
    }

    /// Some of the bits, from bit `low` on.
    pub fn part(&mut self, value: ValueId, low: u32, width: u32) -> ValueId {
        self.apply(Op::Slice(low), width, &[value])
    }

    /// Values side by side, the most significant one first.
    pub fn join(&mut self, parts: &[ValueId]) -> ValueId {
        let width = parts.iter().map(|&part| self.width(part)).sum();
        self.apply(Op::Concat, width, parts)
    }

    /// One of two values.
    pub fn if_else(&mut self, condition: ValueId, a: ValueId, b: ValueId) -> ValueId {
        self.apply(Op::Ite, self.width(a), &[condition, a, b])
    }

    /// Makes a value wider with zeros in front, or cuts it off.
    pub fn resize(&mut self, value: ValueId, width: u32) -> ValueId {
        let own = self.width(value);
        if width <= own {
            return self.part(value, 0, width);
        }
        let zeros = self.small(width - own, 0);
        self.join(&[zeros, value])
    }

    /// The same with copies of the sign.
    pub fn resize_signed(&mut self, value: ValueId, width: u32) -> ValueId {
        if width <= self.width(value) {
            return self.part(value, 0, width);
        }
        self.apply(Op::Sext, width, &[value])
    }
}
