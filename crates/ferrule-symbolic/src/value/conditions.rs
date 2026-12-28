//! Comparisons, and choices between two values.

use super::form::Polynomial;
use super::{ValueId, Values};
use crate::op::{Op, ones};
use num_bigint::BigUint;
use std::sync::Arc;

impl Values {
    pub(super) fn choose(
        &mut self,
        width: u32,
        condition: ValueId,
        a: ValueId,
        b: ValueId,
    ) -> ValueId {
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

    pub(super) fn compare(&mut self, op: Op, a: ValueId, b: ValueId) -> ValueId {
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
    fn build(&mut self, polynomial: &Polynomial) -> ValueId {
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

    /// A sum as what isn't known of it, and the number that is added to that.
    pub(crate) fn split_sum(&mut self, sum: ValueId) -> (ValueId, BigUint) {
        let mut rest = Polynomial::clone(self.polynomial(sum));
        match rest.terms.remove(&Vec::new()) {
            Some(number) => (self.build(&rest), number),
            None => (sum, BigUint::ZERO),
        }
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
