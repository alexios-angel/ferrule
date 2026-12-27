//! Division by a number, in the shapes that compilers give it.
//!
//! `x / 10` becomes `x * M >> s`, because a multiplication is faster. Whether that is right for every
//! `x` follows from `M` and `s` alone. The conditions are those of Granlund and Montgomery, "Division
//! by Invariant Integers using Multiplication" (1994). Such a product gets the normal form of the
//! division that it stands for.

use crate::op::{Op, ones, signed};
use crate::value::{ValueId, Values};
use num_bigint::{BigInt, BigUint};

fn power(exponent: u32) -> BigUint {
    BigUint::from(1u32) << exponent
}

fn bits(number: &BigUint) -> u32 {
    u32::try_from(number.bits()).expect("it is no wider than a value")
}

/// The `d` for which `x * factor >> shift` is `x / d`, for every `x` with so many bits.
fn divisor(factor: &BigUint, shift: u32, width: u32) -> Option<BigUint> {
    let whole = power(shift);
    let divisor = (&whole + factor - 1u32) / factor;
    let excess = factor * &divisor - &whole;
    (excess * ones(width) < whole).then_some(divisor)
}

/// The ends of what a product can be.
fn product_range(a: &(BigInt, BigInt), b: &(BigInt, BigInt)) -> (BigInt, BigInt) {
    let ends = [&a.0 * &b.0, &a.0 * &b.1, &a.1 * &b.0, &a.1 * &b.1];
    let [least, most] = [ends.iter().min(), ends.iter().max()];
    (least.expect("four ends").clone(), most.expect("four ends").clone())
}

/// The same for numbers with a sign. There the shift gives one less than `x / d` if `x` is negative.
fn signed_divisor(factor: &BigUint, shift: u32, width: u32) -> Option<BigUint> {
    let whole = power(shift);
    let divisor = &whole / factor + 1u32;
    let excess = factor * &divisor - &whole;
    let is_right = divisor > BigUint::from(1u32)
        && divisor != power(width - 1)
        && excess << (width - 1) <= whole;
    is_right.then_some(divisor)
}

impl Values {
    /// Some bits of a product, from bit `low` on, if they are what a division gives.
    pub(crate) fn quotient_in(&mut self, width: u32, value: ValueId, low: u32) -> Option<ValueId> {
        self.quotient_in_product(width, value, low)
            .or_else(|| self.quotient_in_sum(width, value, low))
    }

    /// A number and the one value that is multiplied by it.
    fn factor_of(&self, value: ValueId) -> Option<(BigUint, ValueId)> {
        let mut terms = self.polynomial(value).terms.iter();
        match (terms.next(), terms.next()) {
            (Some((product, factor)), None) if product.len() == 1 => {
                Some((factor.clone(), product[0]))
            }
            _ => None,
        }
    }

    fn quotient_in_product(&mut self, width: u32, value: ValueId, low: u32) -> Option<ValueId> {
        let (factor, inside) = self.factor_of(value)?;
        let whole = self.width(value);
        let zeros = self.leading_zeros(inside);
        if zeros > 0 {
            let own = whole - zeros;
            let by = divisor(&factor, low, own)?;
            let inside = self.part(inside, 0, own);
            let quotient = self.quotient(inside, &by);
            return Some(self.resize(quotient, width));
        }
        let &[inside] = self.args_of(inside, Op::Sext)? else { return None };
        let own = self.width(inside);
        let factor = signed((&factor, whole));
        if factor < BigInt::ZERO {
            return self.less_than_product(width, value, low, inside);
        }
        let by = signed_divisor(factor.magnitude(), low, own)?;
        let shifted = self.shifted_quotient(inside, &by);
        Some(self.resize_signed(shifted, width))
    }

    /// If the factor doesn't fit with its sign, compilers use one that is 2^n less, and add `x`
    /// afterwards. This takes that `x` off again.
    fn less_than_product(
        &mut self,
        width: u32,
        value: ValueId,
        low: u32,
        inside: ValueId,
    ) -> Option<ValueId> {
        let (whole, own) = (self.width(value), self.width(inside));
        if low != own || width != own {
            return None;
        }
        let (factor, wide) = self.factor_of(value)?;
        let factor = signed((&factor, whole)) + BigInt::from(power(own));
        let factor = factor.to_biguint().filter(|factor| *factor > BigUint::ZERO)?;
        let factor = self.number(whole, &factor);
        let product = self.apply(Op::Mul, whole, &[factor, wide]);
        let high = self.part(product, low, width);
        Some(self.minus(high, inside))
    }

    /// `(x - t >> 1) + t >> s`, where `t` is the front of a product with `x`. This is how a factor
    /// with one bit too many is avoided.
    fn quotient_in_sum(&mut self, width: u32, value: ValueId, low: u32) -> Option<ValueId> {
        let own = self.width(value);
        let one = BigUint::from(1u32);
        let terms = &self.polynomial(value).terms;
        let halves = terms.iter().filter(|(product, factor)| product.len() == 1 && **factor == one);
        let halves: Vec<ValueId> = halves.map(|(product, _)| product[0]).collect();
        let (inside, factor) =
            halves.into_iter().find_map(|half| self.half_of_rest(value, half))?;
        let by = divisor(&(factor + power(own)), own + 1 + low, own)?;
        let quotient = self.quotient(inside, &by);
        Some(self.resize(quotient, width))
    }

    /// `x` and the factor of the product, if a value is `half + t` and `half` is `x - t >> 1`.
    fn half_of_rest(&mut self, value: ValueId, half: ValueId) -> Option<(ValueId, BigUint)> {
        let own = self.width(value);
        let &[zero, rest] = self.args_of(half, Op::Concat)? else { return None };
        let &[difference] = self.args_of(rest, Op::Slice(1))? else { return None };
        if self.width(zero) != 1 || self.leading_zeros(half) == 0 {
            return None;
        }
        let front = self.minus(value, half);
        let inside = self.plus(difference, front);
        let &[product] = self.args_of(front, Op::Slice(own))? else { return None };
        let (factor, wide) = self.factor_of(product)?;
        let is_same = self.width(product) >= 2 * own
            && self.leading_zeros(wide) == self.width(wide) - own
            && self.part(wide, 0, own) == inside;
        (is_same && self.width(inside) == own && factor < power(own)).then_some((inside, factor))
    }

    /// `x / d` without signs.
    pub(crate) fn quotient(&mut self, value: ValueId, by: &BigUint) -> ValueId {
        let width = self.width(value);
        if *by == BigUint::from(1u32) {
            return value;
        }
        if *by > ones(width) {
            return self.small(width, 0);
        }
        let by = self.number(width, by);
        self.apply(Op::Udiv, width, &[value, by])
    }

    /// A division by a number that isn't a power of 2. The result shows how many bits it can have.
    pub(crate) fn divide_by_number(&mut self, value: ValueId, by: &BigUint) -> ValueId {
        let width = self.width(value);
        let even = u32::try_from(by.trailing_zeros().unwrap_or(0)).expect("it fits");
        let cut = even.max(self.leading_zeros(value));
        if cut > 0 {
            let rest = self.part(value, even, width - cut);
            let quotient = self.quotient(rest, &(by >> even));
            return self.resize(quotient, width);
        }
        if let Some((inside, first)) = self.divided_before(value) {
            return self.quotient(inside, &(first * by));
        }
        let most = bits(&(ones(width) / by));
        let by = self.number(width, by);
        let quotient = self.keep(Op::Udiv, width, &[value, by]);
        let quotient = self.keep(Op::Slice(0), most, &[quotient]);
        self.resize(quotient, width)
    }

    /// `x` and `a`, if a value is the bits that `x / a` can have.
    fn divided_before(&self, value: ValueId) -> Option<(ValueId, BigUint)> {
        let &[division] = self.args_of(value, Op::Slice(0))? else { return None };
        let &[inside, by] = self.args_of(division, Op::Udiv)? else { return None };
        Some((inside, self.as_number(by)?.clone()))
    }

    /// `x / d` with signs, minus 1 if `x` is negative, in as few bits as it needs.
    fn shifted_quotient(&mut self, value: ValueId, by: &BigUint) -> ValueId {
        let width = self.width(value);
        if *by > power(width - 1) {
            return self.part(value, width - 1, 1);
        }
        let most = bits(&(power(width - 1) / by)) + 1;
        let by = self.number(width, by);
        let quotient = self.keep(Op::Sdiv, width, &[value, by]);
        let sign = self.sign_of(value);
        let shifted = self.minus(quotient, sign);
        self.keep(Op::Slice(0), most, &[shifted])
    }

    /// 1 if a value is negative, with the width of the value.
    fn sign_of(&mut self, value: ValueId) -> ValueId {
        let width = self.width(value);
        let sign = self.part(value, width - 1, 1);
        self.resize(sign, width)
    }

    /// A division with signs. One by a number becomes what compilers make of it.
    pub(crate) fn divide_signed(&mut self, value: ValueId, by: ValueId) -> ValueId {
        let width = self.width(value);
        let keep = |values: &mut Values| values.keep(Op::Sdiv, width, &[value, by]);
        let Some(number) = self.as_number(by).map(|number| signed((number, width))) else {
            return keep(self);
        };
        let positive = number.magnitude();
        if positive.count_ones() <= 1 {
            return keep(self);
        }
        let narrow = self.signed_bits(value).max(self.signed_bits(by)).max(bits(positive) + 1);
        let inside = self.part(value, 0, narrow);
        let shifted = self.shifted_quotient(inside, positive);
        let sign = self.sign_of(inside);
        let (shifted, sign) = (self.resize_signed(shifted, width), self.resize(sign, width));
        let quotient = self.plus(shifted, sign);
        if number > BigInt::ZERO {
            return quotient;
        }
        let zero = self.small(width, 0);
        self.minus(zero, quotient)
    }

    /// The lowest bits of a remainder, which is `x - x / y * y`.
    pub(crate) fn narrow_remainder(&mut self, op: Op, args: &[ValueId], width: u32) -> ValueId {
        let division = if op == Op::Urem { Op::Udiv } else { Op::Sdiv };
        let quotient = self.apply(division, self.width(args[0]), args);
        let [all, by, quotient] =
            [args[0], args[1], quotient].map(|part| self.part(part, 0, width));
        let whole = self.apply(Op::Mul, width, &[quotient, by]);
        self.minus(all, whole)
    }

    /// The lowest bits of a division of numbers that are narrower than they look.
    pub(crate) fn narrow_division(
        &mut self,
        op: Op,
        args: &[ValueId],
        width: u32,
    ) -> Option<ValueId> {
        let whole = self.width(args[0]);
        let own = match op {
            Op::Udiv => whole - args.iter().map(|&arg| self.leading_zeros(arg)).min()?,
            _ => args.iter().map(|&arg| self.signed_bits(arg)).max()?,
        };
        if own == whole || width > own || own == 0 {
            return None;
        }
        let args = [self.part(args[0], 0, own), self.part(args[1], 0, own)];
        let quotient = self.apply(op, own, &args);
        Some(self.part(quotient, 0, width))
    }
}

/// How large a value can get.
impl Values {
    /// The least and the greatest number that a value can be, if it is read with a sign. Both can be
    /// too far out. `None` if its sum can overflow.
    fn signed_range(&self, value: ValueId) -> Option<(BigInt, BigInt)> {
        let width = self.width(value);
        let (mut least, mut most) = (BigInt::ZERO, BigInt::ZERO);
        for (product, factor) in &self.polynomial(value).terms {
            let factor = signed((factor, width));
            let mut range = (factor.clone(), factor);
            for &part in product {
                range = product_range(&range, &self.range_of_atom(part));
            }
            least += range.0;
            most += range.1;
        }
        let limit = BigInt::from(power(width - 1));
        (-&limit <= least && most < limit).then_some((least, most))
    }

    fn range_of_atom(&self, value: ValueId) -> (BigInt, BigInt) {
        let zeros = self.leading_zeros(value);
        let width = self.width(value) - zeros;
        if zeros > 0 {
            return (BigInt::ZERO, BigInt::from(ones(width)));
        }
        let width = self.args_of(value, Op::Sext).map_or(width, |args| self.width(args[0]));
        let limit = BigInt::from(power(width - 1));
        (-&limit, limit - 1)
    }

    /// So many bits are enough for a value with its sign.
    pub(crate) fn signed_bits(&self, value: ValueId) -> u32 {
        let width = self.width(value);
        let needed = |end: &BigInt| {
            let end = if *end < BigInt::ZERO { -(end + 1i32) } else { end.clone() };
            bits(end.magnitude()) + 1
        };
        let range = self.signed_range(value);
        range.map_or(width, |(least, most)| needed(&least).max(needed(&most)).min(width))
    }

    /// Makes each part of a sum wider with its sign, if the sum can't overflow.
    pub(crate) fn extend_sum(&mut self, width: u32, value: ValueId) -> Option<ValueId> {
        let own = self.width(value);
        let sum = std::sync::Arc::clone(self.polynomial(value));
        let is_sum =
            sum.terms.len() > 1 || self.factor_of(value).is_none_or(|(_, atom)| atom != value);
        if !is_sum || self.signed_range(value).is_none() {
            return None;
        }
        let mut all = self.small(width, 0);
        for (product, factor) in &sum.terms {
            let factor = self.number(own, factor);
            let mut term = self.resize_signed(factor, width);
            for &part in product {
                let part = self.resize_signed(part, width);
                term = self.apply(Op::Mul, width, &[term, part]);
            }
            all = self.plus(all, term);
        }
        Some(all)
    }
}
