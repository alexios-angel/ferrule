//! Machine values that aren't known, each of them stored once.
//!
//! The functions that build a value simplify it. Whatever they give is equal to what was asked for,
//! for every input. If two values have the same normal form, both get the same number.

use crate::form::{Joined, Polynomial};
use crate::op::{Known, Op, compute, ones, signed, wrap};
use ferrule_builtins::Call;
use ferrule_term::{SortId, Store, TermId, View};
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
        let mut seen: std::collections::HashSet<ValueId> = values.iter().copied().collect();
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
    fn unknowns_of(&self, value: ValueId) -> std::collections::HashSet<ValueId> {
        let mut open = vec![value];
        let mut seen = std::collections::HashSet::new();
        while let Some(next) = open.pop() {
            if seen.insert(next) && matches!(self.node(next), Node::Op(..)) {
                open.extend(self.parts_of(next));
            }
        }
        seen.retain(|&value| matches!(self.node(value), Node::Input(_) | Node::Byte(..)));
        seen
    }

    fn is_number(&self, value: ValueId, number: u32) -> bool {
        self.as_number(value).is_some_and(|own| *own == BigUint::from(number))
    }

    fn is_ones(&self, value: ValueId) -> bool {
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
    fn choice_of_numbers(&self, value: ValueId) -> Option<[ValueId; 3]> {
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

/// Arithmetic and bit operations.
impl Values {
    fn arithmetic(&mut self, op: Op, width: u32, args: &[ValueId]) -> ValueId {
        if matches!(op, Op::And | Op::Or | Op::Xor)
            && let Some(value) = self.in_pieces(op, width, args[0], args[1])
        {
            return value;
        }
        if op == Op::Mul
            && let Some(value) = self.times_power(width, args[0], args[1])
        {
            return value;
        }
        let (polynomial, joined) = match op {
            Op::Add => (self.sum(args[0], args[1]), None),
            Op::Mul => (self.polynomial(args[0]).times(self.polynomial(args[1])), None),
            _ => match self.join_bits(op, args) {
                Some(joined) => (Some(self.sum_of_joined(width, &joined)), Some(joined)),
                None => (None, None),
            },
        };
        let Some(polynomial) = polynomial.filter(|polynomial| !polynomial.is_long()) else {
            return self.keep(op, width, args);
        };
        if let Some(number) = polynomial.as_number() {
            return self.number(width, &number);
        }
        if op == Op::Add
            && let Some(value) = self.as_complement(&polynomial)
        {
            return value;
        }
        self.add(width, Node::Op(op, args.into()), Some(polynomial), joined)
    }

    fn sum(&self, a: ValueId, b: ValueId) -> Option<Polynomial> {
        let mut sum = Polynomial::clone(self.polynomial(a));
        sum.add_all(self.polynomial(b), &BigUint::from(1u32));
        Some(sum)
    }

    /// `-1 - x` is `~x`.
    fn as_complement(&mut self, sum: &Polynomial) -> Option<ValueId> {
        if self.by_form.contains_key(sum) {
            return None;
        }
        let mut other = Polynomial::number(sum.width, &ones(sum.width));
        other.add_all(sum, &ones(sum.width));
        let value = *self.by_form.get(&other)?;
        Some(self.not(value))
    }

    fn join_bits(&self, op: Op, args: &[ValueId]) -> Option<Joined> {
        let joined = |index: usize| &self.values[args[index].0 as usize].joined;
        match op {
            Op::And => joined(0).and(joined(1)),
            Op::Or => joined(0).or(joined(1)),
            Op::Xor => joined(0).xor(joined(1)),
            _ => joined(0).not(),
        }
    }

    fn sum_of_joined(&mut self, width: u32, joined: &Joined) -> Polynomial {
        let mut sum = Polynomial::new(width);
        for (part, &factor) in &joined.0 {
            let part = self.all_of(width, part);
            let factor = wrap(&factor.into(), width);
            sum.add_all(&Arc::clone(self.polynomial(part)), &factor);
        }
        sum
    }

    /// Several values joined by `&`. None of them is taken apart any further.
    fn all_of(&mut self, width: u32, part: &[ValueId]) -> ValueId {
        let mut mask = ones(width);
        let mut others = Vec::new();
        for &value in part {
            match self.as_number(value) {
                Some(number) => mask &= number,
                None => others.push(value),
            }
        }
        let mask = self.number(width, &mask);
        if others.is_empty() || self.is_number(mask, 0) {
            return mask;
        }
        if self.leading_zeros(mask) > 0 {
            others.push(mask);
            let all = others.into_iter().reduce(|a, b| self.narrow_and(width, a, b));
            return all.expect("the mask is one of them");
        }
        if !self.is_ones(mask) {
            others.push(mask);
            others.sort_unstable();
        }
        if let &[value] = &others[..] {
            return value;
        }
        let joined = Joined([(others.clone(), 1)].into());
        self.add(width, Node::Op(Op::And, others.into()), None, Some(joined))
    }

    /// `&` of two values, by way of [`Values::in_pieces`] if that has something to say.
    fn narrow_and(&mut self, width: u32, a: ValueId, b: ValueId) -> ValueId {
        if let Some(value) = self.in_pieces(Op::And, width, a, b) {
            return value;
        }
        let mut both = [a, b];
        both.sort_unstable();
        let joined = Joined([(both.to_vec(), 1)].into());
        self.add(width, Node::Op(Op::And, both.into()), None, Some(joined))
    }

    /// Works on the parts one by one, if one of the values is put together from parts and knows
    /// some of them, or if the front of the result is known.
    fn in_pieces(&mut self, op: Op, width: u32, a: ValueId, b: ValueId) -> Option<ValueId> {
        let zeros = [self.leading_zeros(a), self.leading_zeros(b)];
        let zeros = if op == Op::And { zeros[0].max(zeros[1]) } else { zeros[0].min(zeros[1]) };
        let cut = if zeros > 0 {
            width - zeros
        } else {
            self.known_edge(a).or_else(|| self.known_edge(b))?
        };
        if cut == 0 {
            return Some(self.small(width, 0));
        }
        let mut half = |low: u32, size: u32| {
            let (a, b) = (self.part(a, low, size), self.part(b, low, size));
            self.apply(op, size, &[a, b])
        };
        let (high, low) = (half(cut, width - cut), half(0, cut));
        Some(self.join(&[high, low]))
    }

    /// Where the last part of a value begins or ends that is put together from parts, some of which
    /// are numbers.
    fn known_edge(&self, value: ValueId) -> Option<u32> {
        let parts = self.args_of(value, Op::Concat)?;
        let known = parts.iter().any(|&part| self.as_number(part).is_some());
        known.then(|| self.width(*parts.last().expect("it has parts")))
    }

    /// A multiplication by a power of 2 is a shift.
    fn times_power(&mut self, width: u32, a: ValueId, b: ValueId) -> Option<ValueId> {
        let (value, factor) = if self.as_number(a).is_some() { (b, a) } else { (a, b) };
        let factor = self.as_number(factor)?;
        if factor.count_ones() != 1 || factor.bits() == 1 {
            return None;
        }
        let by = u32::try_from(factor.bits() - 1).expect("it is smaller than the width");
        Some(self.shift_left(width, value, by))
    }

    fn shift_left(&mut self, width: u32, value: ValueId, by: u32) -> ValueId {
        let mut polynomial = Polynomial::new(width);
        polynomial.add_all(&Arc::clone(self.polynomial(value)), &(BigUint::from(1u32) << by));
        if let Some(number) = polynomial.as_number() {
            return self.number(width, &number);
        }
        let zeros = self.small(by, 0);
        let rest = self.part(value, 0, width - by);
        let parts = self.flat_parts(&[rest, zeros]);
        if let &[value] = &parts[..] {
            return value;
        }
        let node = Node::Op(Op::Concat, parts.into());
        self.add(width, node, Some(polynomial), None)
    }

    fn shift(&mut self, op: Op, width: u32, value: ValueId, by: ValueId) -> ValueId {
        let Some(by_number) = self.as_number(by) else {
            if self.is_number(value, 0) {
                return value;
            }
            let by = self.saturated(by, width);
            return self.keep(op, width, &[value, by]);
        };
        let by = u32::try_from(by_number).unwrap_or(width).min(width);
        match op {
            _ if by == 0 => value,
            Op::Ashr => {
                let by = by.min(width - 1);
                let rest = self.part(value, by, width - by);
                self.resize_signed(rest, width)
            }
            _ if by == width => self.small(width, 0),
            Op::Shl => self.shift_left(width, value, by),
            _ => {
                let rest = self.part(value, by, width - by);
                self.resize(rest, width)
            }
        }
    }

    /// A division without signs. One by a power of 2 is a shift.
    fn divide(&mut self, op: Op, width: u32, value: ValueId, by: ValueId) -> ValueId {
        let power = self.as_number(by).filter(|by| by.count_ones() == 1).map(BigUint::bits);
        let Some(power) = power else {
            if op == Op::Urem {
                return self.remainder(op, Op::Udiv, width, value, by);
            }
            return match self.as_number(by).filter(|by| **by != BigUint::ZERO).cloned() {
                Some(by) => self.divide_by_number(value, &by),
                None => self.keep(op, width, &[value, by]),
            };
        };
        let power = u32::try_from(power - 1).expect("it is smaller than the width");
        match op {
            Op::Udiv => {
                let rest = self.part(value, power, width - power);
                self.resize(rest, width)
            }
            _ if power == 0 => self.small(width, 0),
            _ => {
                let rest = self.part(value, 0, power);
                self.resize(rest, width)
            }
        }
    }

    /// `a % b` is `a - a / b * b`, and that is its normal form. It is right for `b = 0` as well, where
    /// SMT-LIB says that the remainder is `a`.
    fn remainder(
        &mut self,
        op: Op,
        division: Op,
        width: u32,
        value: ValueId,
        by: ValueId,
    ) -> ValueId {
        let quotient = self.apply(division, width, &[value, by]);
        let whole = self.polynomial(quotient).times(self.polynomial(by));
        let rest = whole.map(|whole| {
            let mut rest = Polynomial::clone(self.polynomial(value));
            rest.add_all(&whole, &ones(width));
            rest
        });
        let rest = rest.filter(|rest| !rest.is_long());
        self.add(width, Node::Op(op, [value, by].into()), rest, None)
    }

    /// The distance of a shift with the width of what is shifted. If it doesn't fit, it is too
    /// large in any case.
    fn saturated(&mut self, by: ValueId, width: u32) -> ValueId {
        let own = self.width(by);
        if own <= width {
            return self.resize(by, width);
        }
        let (high, low) = (self.part(by, width, own - width), self.part(by, 0, width));
        let zero = self.small(own - width, 0);
        let fits = self.equal(high, zero);
        let most = self.number(width, &ones(width));
        // For a single bit, "all ones" is 1, which is its width and so too large as well.
        self.if_else(fits, low, most)
    }
}

/// Parts of values.
impl Values {
    /// If a value is this number, some of its parts are numbers as well. Gives each with its number,
    /// the value itself first. Other values can have the same parts, such as one that is wider.
    pub fn known_parts(&mut self, value: ValueId, number: ValueId) -> Vec<(ValueId, ValueId)> {
        let mut known = vec![(value, number)];
        let mut at = 0;
        while let Some(&(value, number)) = known.get(at) {
            at += 1;
            let (Node::Op(Op::Concat, parts) | Node::Op(Op::Sext, parts)) =
                self.node(value).clone()
            else {
                continue;
            };
            let mut low = 0;
            for &part in parts.iter().rev() {
                let width = self.width(part);
                known.push((part, self.part(number, low, width)));
                low += width;
            }
        }
        known.retain(|&(part, _)| self.as_number(part).is_none());
        known
    }

    fn slice(&mut self, width: u32, value: ValueId, low: u32) -> ValueId {
        if self.width(value) == width {
            return value;
        }
        let Node::Op(op, args) = self.node(value).clone() else {
            return self.keep(Op::Slice(low), width, &[value]);
        };
        match op {
            Op::Slice(more) => self.part(args[0], low + more, width),
            Op::Concat => self.slice_parts(width, &args, low),
            Op::Sext => self.slice_extended(width, args[0], low),
            Op::And | Op::Or | Op::Xor | Op::Not => {
                let args: Vec<ValueId> =
                    args.iter().map(|&arg| self.part(arg, low, width)).collect();
                self.fold(op, width, &args)
            }
            Op::Add | Op::Mul if low == 0 => {
                let args: Vec<ValueId> = args.iter().map(|&arg| self.part(arg, 0, width)).collect();
                self.fold(op, width, &args)
            }
            Op::Ite => {
                let (a, b) = (self.part(args[1], low, width), self.part(args[2], low, width));
                self.if_else(args[0], a, b)
            }
            Op::Udiv | Op::Sdiv if low == 0 => {
                let narrow = self.narrow_division(op, &args, width);
                narrow.unwrap_or_else(|| self.keep(Op::Slice(low), width, &[value]))
            }
            Op::Urem | Op::Srem if low == 0 => self.narrow_remainder(op, &args, width),
            _ => match self.quotient_in(width, value, low) {
                Some(quotient) => quotient,
                None => self.keep(Op::Slice(low), width, &[value]),
            },
        }
    }

    /// Some bits of a number that was made wider with its sign.
    fn slice_extended(&mut self, width: u32, inside: ValueId, low: u32) -> ValueId {
        let own = self.width(inside);
        if low + width <= own {
            return self.part(inside, low, width);
        }
        let start = low.min(own - 1);
        let rest = self.part(inside, start, own - start);
        self.resize_signed(rest, width)
    }

    /// `&` can have more than two arguments inside.
    fn fold(&mut self, op: Op, width: u32, args: &[ValueId]) -> ValueId {
        if op == Op::Not {
            return self.apply(op, width, args);
        }
        let all = args.iter().copied().reduce(|a, b| self.apply(op, width, &[a, b]));
        all.expect("every operation has an argument")
    }

    fn slice_parts(&mut self, width: u32, parts: &[ValueId], low: u32) -> ValueId {
        let mut found = Vec::new();
        let mut start = 0;
        for &part in parts.iter().rev() {
            let end = start + self.width(part);
            let (from, to) = (low.max(start), (low + width).min(end));
            if from < to {
                found.push(self.part(part, from - start, to - from));
            }
            start = end;
        }
        found.reverse();
        self.join(&found)
    }

    fn concat(&mut self, width: u32, parts: &[ValueId]) -> ValueId {
        let parts = self.flat_parts(parts);
        if let &[value] = &parts[..] {
            return value;
        }
        // A choice between two numbers stays one if there are only numbers around it.
        let open: Vec<usize> =
            (0..parts.len()).filter(|&at| self.as_number(parts[at]).is_none()).collect();
        if let &[at] = &open[..]
            && let Some([condition, a, b]) = self.choice_of_numbers(parts[at])
        {
            let sides = [a, b].map(|side| {
                let mut parts = parts.clone();
                parts[at] = side;
                self.join(&parts)
            });
            return self.if_else(condition, sides[0], sides[1]);
        }
        self.keep(Op::Concat, width, &parts)
    }

    /// The parts of parts, with those put together that belong together.
    fn flat_parts(&mut self, parts: &[ValueId]) -> Vec<ValueId> {
        let mut flat: Vec<ValueId> = Vec::new();
        for &part in parts {
            let inside = self.args_of(part, Op::Concat).map_or_else(|| vec![part], <[_]>::to_vec);
            for part in inside {
                match flat.last().and_then(|&last| self.neighbours(last, part)) {
                    Some(both) => *flat.last_mut().expect("there is one") = both,
                    None => flat.push(part),
                }
            }
        }
        flat
    }

    /// Two parts next to each other as one, if they are numbers or come from the same value.
    fn neighbours(&mut self, high: ValueId, low: ValueId) -> Option<ValueId> {
        let (above, below) = (self.width(high), self.width(low));
        if let (Some(a), Some(b)) = (self.as_number(high), self.as_number(low)) {
            let both = (a << below) | b;
            return Some(self.number(above + below, &both));
        }
        self.sign_and_value(high, low).or_else(|| self.neighbouring_slices(high, low))
    }

    /// Copies of a sign and the value that has it.
    fn sign_and_value(&mut self, high: ValueId, low: ValueId) -> Option<ValueId> {
        let (above, below) = (self.width(high), self.width(low));
        let sign = self.args_of(high, Op::Sext).map_or(high, |args| args[0]);
        let is_open = self.as_number(sign).is_none();
        let is_sign = is_open && self.width(sign) == 1 && below > 1;
        (is_sign && self.part(low, below - 1, 1) == sign)
            .then(|| self.resize_signed(low, above + below))
    }

    fn neighbouring_slices(&mut self, high: ValueId, low: ValueId) -> Option<ValueId> {
        let (above, below) = (self.width(high), self.width(low));
        let Node::Op(Op::Slice(from), args) = self.node(high) else { return None };
        let (from, whole) = (*from, args[0]);
        let start = from.checked_sub(below)?;
        (self.part(whole, start, below) == low).then(|| self.part(whole, start, above + below))
    }

    fn extend_sign(&mut self, width: u32, value: ValueId) -> ValueId {
        if self.width(value) == width {
            return value;
        }
        if self.leading_zeros(value) > 0 {
            return self.resize(value, width);
        }
        if let Some([condition, a, b]) = self.choice_of_numbers(value) {
            let (a, b) = (self.resize_signed(a, width), self.resize_signed(b, width));
            return self.if_else(condition, a, b);
        }
        if let Some(sum) = self.extend_sum(width, value) {
            return sum;
        }
        let inside = self.args_of(value, Op::Sext).map_or(value, |args| args[0]);
        if self.width(inside) > 1 {
            return self.keep(Op::Sext, width, &[inside]);
        }
        // Copies of a single bit are 0 or -1, so they are the same as minus that bit.
        let bit = self.resize(inside, width);
        let mut negative = Polynomial::new(width);
        negative.add_all(&Arc::clone(self.polynomial(bit)), &ones(width));
        self.add(width, Node::Op(Op::Sext, [inside].into()), Some(negative), None)
    }
}

/// Conditions.
impl Values {
    fn choose(&mut self, width: u32, condition: ValueId, a: ValueId, b: ValueId) -> ValueId {
        if a == b || self.is_number(condition, 1) {
            return a;
        }
        if self.is_number(condition, 0) {
            return b;
        }
        if let Some(&[opposite]) = self.args_of(condition, Op::Not) {
            return self.if_else(opposite, b, a);
        }
        if width == 1 {
            let other = self.not(condition);
            let (a, b) = (self.and(condition, a), self.and(other, b));
            return self.or(a, b);
        }
        if self.is_number(b, 0) && self.is_number(a, 1) {
            return self.resize(condition, width);
        }
        if self.is_number(a, 0) && self.is_number(b, 1) {
            let other = self.not(condition);
            return self.resize(other, width);
        }
        if self.is_number(b, 0) && self.is_ones(a) {
            return self.resize_signed(condition, width);
        }
        let same = |values: &Values, side: ValueId, at: usize| match values.args_of(side, Op::Ite) {
            Some(args) if args[0] == condition => args[at],
            _ => side,
        };
        let (new_a, new_b) = (same(self, a, 1), same(self, b, 2));
        if (new_a, new_b) != (a, b) {
            return self.if_else(condition, new_a, new_b);
        }
        self.keep(Op::Ite, width, &[condition, a, b])
    }

    fn compare(&mut self, op: Op, a: ValueId, b: ValueId) -> ValueId {
        if a == b {
            return self.bool(op == Op::Eq);
        }
        // A comparison with a choice between numbers is that choice, its opposite, or decided.
        if let (Some([condition, x, y]), Some(_)) = (self.choice_of_numbers(a), self.as_number(b)) {
            let (x, y) = (self.apply(op, 1, &[x, b]), self.apply(op, 1, &[y, b]));
            return self.if_else(condition, x, y);
        }
        if let (Some(_), Some([condition, x, y])) = (self.as_number(a), self.choice_of_numbers(b)) {
            let (x, y) = (self.apply(op, 1, &[a, x]), self.apply(op, 1, &[a, y]));
            return self.if_else(condition, x, y);
        }
        match op {
            Op::Eq => self.compare_equal(a, b),
            Op::Ult => self.compare_unsigned(a, b),
            _ => self.compare_signed(a, b),
        }
    }

    fn compare_equal(&mut self, a: ValueId, b: ValueId) -> ValueId {
        let width = self.width(a);
        let mut difference = Polynomial::clone(self.polynomial(a));
        difference.add_all(&Arc::clone(self.polynomial(b)), &ones(width));
        if let Some(number) = difference.as_number() {
            return self.bool(number == BigUint::ZERO);
        }
        if width == 1 {
            let different = self.apply(Op::Xor, 1, &[a, b]);
            return self.not(different);
        }
        let (a, b) = if difference.is_long() { (a, b) } else { self.two_sides(&difference) };
        let (value, number) = if self.as_number(a).is_some() { (b, a) } else { (a, b) };
        if self.as_number(number).is_some()
            && let Some(result) = self.equal_number(value, number)
        {
            return result;
        }
        let args = if self.as_number(b).is_some() || a < b { [a, b] } else { [b, a] };
        self.keep(Op::Eq, 1, &args)
    }

    /// Compares a value that is put together from parts, or has copies of its sign, with a number.
    fn equal_number(&mut self, value: ValueId, number: ValueId) -> Option<ValueId> {
        let width = self.width(value);
        if let Some(&[a, b]) = self.args_of(value, Op::Xor)
            && self.is_number(number, 0)
        {
            return Some(self.equal(a, b));
        }
        if let Some(&[inside]) = self.args_of(value, Op::Sext) {
            let low = self.part(number, 0, self.width(inside));
            let is_possible = self.resize_signed(low, width) == number;
            return Some(if is_possible { self.equal(inside, low) } else { self.bool(false) });
        }
        self.known_edge(value)?;
        let parts = self.args_of(value, Op::Concat)?.to_vec();
        Some(self.equal_parts(&parts, number))
    }

    /// Whether each part is what a number has in its place.
    fn equal_parts(&mut self, parts: &[ValueId], number: ValueId) -> ValueId {
        let (mut all, mut at) = (self.bool(true), self.width(number));
        for &part in parts {
            at -= self.width(part);
            let wanted = self.part(number, at, self.width(part));
            let same = self.equal(part, wanted);
            all = self.and(all, same);
        }
        all
    }

    /// `x - y - 5 = 0` as `x` and `y + 5`. Both signs of the difference give the same two sides.
    fn two_sides(&mut self, difference: &Polynomial) -> (ValueId, ValueId) {
        let width = difference.width;
        let half = BigUint::from(1u32) << (width - 1);
        let first = difference.terms.iter().find(|(product, _)| !product.is_empty());
        let turn = first.is_some_and(|(_, factor)| *factor > half);
        // The number always goes to the right side.
        let is_right = |(product, factor): &(&Vec<ValueId>, &BigUint)| {
            product.is_empty() || (**factor > half) != turn
        };
        let sides = [false, true].map(|right| {
            let terms = difference.terms.iter().filter(|term| is_right(term) == right);
            let terms = terms.map(|(product, factor)| (product.clone(), factor.clone())).collect();
            let sign = if turn == right { BigUint::from(1u32) } else { ones(width) };
            let mut side = Polynomial::new(width);
            side.add_all(&Polynomial { width, terms }, &sign);
            self.build(&side)
        });
        (sides[0], sides[1])
    }

    /// The value of a polynomial.
    pub(crate) fn build(&mut self, polynomial: &Polynomial) -> ValueId {
        if let Some(&value) = self.by_form.get(polynomial) {
            return value;
        }
        let width = polynomial.width;
        let mut sum = self.small(width, 0);
        for (product, factor) in &polynomial.terms {
            let mut term = self.number(width, factor);
            for &value in product {
                term = self.apply(Op::Mul, width, &[term, value]);
            }
            sum = self.plus(sum, term);
        }
        sum
    }

    /// An equality as a value and what it is equal to. There is none if no value stands alone.
    pub fn solve(&mut self, condition: ValueId) -> Option<(ValueId, ValueId)> {
        let &[a, b] = self.args_of(condition, Op::Eq)? else { return None };
        let width = self.width(a);
        let mut difference = Polynomial::clone(self.polynomial(a));
        difference.add_all(&Arc::clone(self.polynomial(b)), &ones(width));
        let mut products = difference.terms.keys();
        products.find_map(|product| self.solve_for(&difference, product))
    }

    /// What a value is, if the sum of it and other things is 0.
    fn solve_for(&mut self, sum: &Polynomial, product: &[ValueId]) -> Option<(ValueId, ValueId)> {
        let &[value] = product else { return None };
        let mut rest = sum.clone();
        let factor = rest.terms.remove(product)?;
        // `x + rest = 0` or `-x + rest = 0`.
        let (one, minus_one) = (BigUint::from(1u32), ones(sum.width));
        let sign = match factor {
            factor if factor == one => minus_one,
            factor if factor == minus_one => one,
            _ => return None,
        };
        let mut other = Polynomial::new(sum.width);
        other.add_all(&rest, &sign);
        let other = self.build(&other);
        (!self.contains(other, value)).then_some((value, other))
    }

    fn compare_unsigned(&mut self, a: ValueId, b: ValueId) -> ValueId {
        let width = self.width(a);
        if self.is_number(b, 0) || self.is_ones(a) {
            return self.bool(false);
        }
        if self.is_number(b, 1) {
            let zero = self.small(width, 0);
            return self.equal(a, zero);
        }
        if self.is_number(a, 0) {
            let zero = self.equal(a, b);
            return self.not(zero);
        }
        let zeros = self.leading_zeros(a).min(self.leading_zeros(b));
        if zeros > 0 {
            let (a, b) = (self.part(a, 0, width - zeros), self.part(b, 0, width - zeros));
            return self.apply(Op::Ult, 1, &[a, b]);
        }
        // The larger one of two numbers with a different count of zeros in front, if it is known.
        if self.leading_zeros(a) > 0 && self.as_number(b).is_some() {
            return self.bool(true);
        }
        if self.leading_zeros(b) > 0 && self.as_number(a).is_some() {
            return self.bool(false);
        }
        self.keep(Op::Ult, 1, &[a, b])
    }

    fn compare_signed(&mut self, a: ValueId, b: ValueId) -> ValueId {
        let width = self.width(a);
        if width == 1 {
            return self.apply(Op::Ult, 1, &[b, a]);
        }
        if self.is_number(b, 0) {
            return self.part(a, width - 1, 1);
        }
        if self.leading_zeros(a) > 0 && self.leading_zeros(b) > 0 {
            return self.apply(Op::Ult, 1, &[a, b]);
        }
        let narrow = self.signed_bits(a).max(self.signed_bits(b));
        if narrow < width {
            let (a, b) = (self.part(a, 0, narrow), self.part(b, 0, narrow));
            return self.apply(Op::Slt, 1, &[a, b]);
        }
        self.keep(Op::Slt, 1, &[a, b])
    }
}
