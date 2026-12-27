//! A normal form for arithmetic mixed with bit operations.
//!
//! In each bit, `x | y` is `x + y - x*y`, where the last product is `x & y`. So any mix of `&`,
//! `|`, `^` and `~` is a sum of values that are joined by `&` only. For the numbers as a whole that
//! means `(x | y) = x + y - (x & y)`, and `~x = -1 - x`. What is left is an ordinary polynomial,
//! computed modulo 2^n. Two values with the same polynomial are equal.

use crate::op::ones;
use crate::value::ValueId;
use num_bigint::BigUint;
use std::collections::BTreeMap;

/// A longer polynomial, or a longer sum of joined bits, isn't worked out.
const LONGEST: usize = 48;

/// A sum of products. Each product is a sorted list of values that can't be taken apart, and has a
/// factor other than 0. The empty product is 1.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Polynomial {
    pub(crate) width: u32,
    pub(crate) terms: BTreeMap<Vec<ValueId>, BigUint>,
}

impl Polynomial {
    pub(crate) fn new(width: u32) -> Polynomial {
        Polynomial { width, terms: BTreeMap::new() }
    }

    pub(crate) fn number(width: u32, value: &BigUint) -> Polynomial {
        let mut sum = Polynomial::new(width);
        sum.add(Vec::new(), value.clone());
        sum
    }

    pub(crate) fn atom(width: u32, value: ValueId) -> Polynomial {
        Polynomial { width, terms: BTreeMap::from([(vec![value], BigUint::from(1u32))]) }
    }

    fn add(&mut self, product: Vec<ValueId>, factor: BigUint) {
        let sum = self.terms.entry(product.clone()).or_default();
        *sum = (&*sum + factor) & ones(self.width);
        if *sum == BigUint::ZERO {
            self.terms.remove(&product);
        }
    }

    /// Adds another one, `factor` times.
    pub(crate) fn add_all(&mut self, other: &Polynomial, factor: &BigUint) {
        for (product, own) in &other.terms {
            self.add(product.clone(), own * factor);
        }
    }

    pub(crate) fn times(&self, other: &Polynomial) -> Option<Polynomial> {
        if self.terms.len() * other.terms.len() > LONGEST {
            return None;
        }
        let mut all = Polynomial::new(self.width);
        for (a, factor) in &self.terms {
            for (b, other) in &other.terms {
                let mut product = [&a[..], &b[..]].concat();
                product.sort_unstable();
                all.add(product, factor * other);
            }
        }
        Some(all)
    }

    /// The number that it is, if it is one.
    pub(crate) fn as_number(&self) -> Option<BigUint> {
        match self.terms.first_key_value() {
            None => Some(BigUint::ZERO),
            Some((product, factor)) if product.is_empty() && self.terms.len() == 1 => {
                Some(factor.clone())
            }
            _ => None,
        }
    }

    pub(crate) fn is_long(&self) -> bool {
        self.terms.len() > LONGEST
    }
}

/// Bits as a sum. Each part is a sorted list of values joined by `&`, and the empty list stands for
/// ones everywhere. The factors are those of a single bit, so they can be negative.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Joined(pub(crate) BTreeMap<Vec<ValueId>, i64>);

impl Joined {
    pub(crate) fn ones() -> Joined {
        Joined(BTreeMap::from([(Vec::new(), 1)]))
    }

    pub(crate) fn value(value: ValueId) -> Joined {
        Joined(BTreeMap::from([(vec![value], 1)]))
    }

    fn add(&mut self, part: Vec<ValueId>, factor: i64) -> Option<()> {
        let sum = self.0.entry(part.clone()).or_default();
        *sum = sum.checked_add(factor)?;
        if *sum == 0 {
            self.0.remove(&part);
        }
        Some(())
    }

    /// `a + b * factor`, bit by bit.
    fn plus(mut self, other: &Joined, factor: i64) -> Option<Joined> {
        for (part, own) in &other.0 {
            self.add(part.clone(), own.checked_mul(factor)?)?;
        }
        (self.0.len() <= LONGEST).then_some(self)
    }

    pub(crate) fn and(&self, other: &Joined) -> Option<Joined> {
        if self.0.len() * other.0.len() > LONGEST {
            return None;
        }
        let mut all = Joined(BTreeMap::new());
        for (a, factor) in &self.0 {
            for (b, other) in &other.0 {
                let mut part = [&a[..], &b[..]].concat();
                part.sort_unstable();
                part.dedup();
                all.add(part, factor.checked_mul(*other)?)?;
            }
        }
        Some(all)
    }

    pub(crate) fn or(&self, other: &Joined) -> Option<Joined> {
        self.clone().plus(other, 1)?.plus(&self.and(other)?, -1)
    }

    pub(crate) fn xor(&self, other: &Joined) -> Option<Joined> {
        self.clone().plus(other, 1)?.plus(&self.and(other)?, -2)
    }

    pub(crate) fn not(&self) -> Option<Joined> {
        Joined::ones().plus(self, -1)
    }
}
