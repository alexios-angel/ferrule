//! Arithmetic, bit operations and shifts.

use super::form::{Joined, Polynomial};
use super::{Node, ValueId, Values};
use crate::op::{Op, ones, wrap};
use num_bigint::BigUint;
use std::sync::Arc;

impl Values {
    pub(super) fn arithmetic(&mut self, op: Op, width: u32, args: &[ValueId]) -> ValueId {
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
    pub(super) fn known_edge(&self, value: ValueId) -> Option<u32> {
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

    pub(super) fn shift(&mut self, op: Op, width: u32, value: ValueId, by: ValueId) -> ValueId {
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
    pub(super) fn divide(&mut self, op: Op, width: u32, value: ValueId, by: ValueId) -> ValueId {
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
    pub(super) fn remainder(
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
