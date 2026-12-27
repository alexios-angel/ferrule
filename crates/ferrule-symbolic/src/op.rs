//! What each operation on machine values gives for known numbers.
//!
//! A value has a number of bits, and a Boolean is a value of one bit.

use ferrule_builtins::Builtin;
use num_bigint::{BigInt, BigUint, Sign};
use std::hash::{Hash, Hasher};

/// An operation. All arguments have the width of the result, unless something else is said.
#[derive(Clone, Copy)]
pub(crate) enum Op {
    Add,
    Mul,
    And,
    Or,
    Xor,
    Not,
    /// By as many bits as the second argument says. Past the end only zeros are left.
    Shl,
    Lshr,
    /// Past the end only copies of the sign are left.
    Ashr,
    /// A program never gets the result of a division by 0. But such a division can be inside of a
    /// choice that isn't taken, so it has the same result here as in SMT-LIB.
    Udiv,
    Urem,
    Sdiv,
    Srem,
    /// One bit, from two values of any width.
    Eq,
    Ult,
    Slt,
    /// As many bits as the result has, from this one on.
    Slice(u32),
    /// Any number of parts, the most significant one first.
    Concat,
    /// More copies of the sign in front.
    Sext,
    /// The first argument has one bit, and chooses between the other two.
    Ite,
    /// An operation from the table of built-in ones, whose first argument is read as an integer
    /// with a sign if `integer` says so. `number` is a last argument that is always known.
    Table {
        builtin: &'static Builtin,
        integer: bool,
        number: Option<u32>,
    },
}

impl Op {
    /// Something that is different for every operation.
    fn key(self) -> (&'static str, u32) {
        match self {
            Op::Add => ("add", 0),
            Op::Mul => ("mul", 0),
            Op::And => ("and", 0),
            Op::Or => ("or", 0),
            Op::Xor => ("xor", 0),
            Op::Not => ("not", 0),
            Op::Shl => ("shl", 0),
            Op::Lshr => ("lshr", 0),
            Op::Ashr => ("ashr", 0),
            Op::Udiv => ("udiv", 0),
            Op::Urem => ("urem", 0),
            Op::Sdiv => ("sdiv", 0),
            Op::Srem => ("srem", 0),
            Op::Eq => ("eq", 0),
            Op::Ult => ("ult", 0),
            Op::Slt => ("slt", 0),
            Op::Slice(low) => ("slice", low),
            Op::Concat => ("concat", 0),
            Op::Sext => ("sext", 0),
            Op::Ite => ("ite", 0),
            Op::Table { builtin, number, .. } => (builtin.hook, number.unwrap_or(0)),
        }
    }

    pub(crate) fn name(self) -> &'static str {
        self.key().0
    }
}

impl PartialEq for Op {
    fn eq(&self, other: &Op) -> bool {
        self.key() == other.key()
    }
}

impl Eq for Op {}

impl std::fmt::Debug for Op {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let (name, number) = self.key();
        write!(f, "{name}{number}")
    }
}

impl Hash for Op {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}

/// A number and how many bits it has.
pub(crate) type Known<'a> = (&'a BigUint, u32);

/// The number whose bits are all ones.
pub(crate) fn ones(width: u32) -> BigUint {
    (BigUint::from(1u32) << width) - 1u32
}

pub(crate) fn signed((value, width): Known) -> BigInt {
    let number = BigInt::from(value.clone());
    if value.bit(u64::from(width) - 1) { number - (BigInt::from(1) << width) } else { number }
}

/// Cuts a number to so many bits.
pub(crate) fn wrap(value: &BigInt, width: u32) -> BigUint {
    let modulus = BigInt::from(1) << width;
    let rest = value % &modulus;
    let rest = if rest.sign() == Sign::Minus { rest + modulus } else { rest };
    rest.to_biguint().expect("it isn't negative any more")
}

/// The result of an operation other than one from the table.
pub(crate) fn compute(op: Op, width: u32, args: &[Known]) -> BigUint {
    let a = args[0].0;
    let b = args.get(1).map(|arg| arg.0);
    let second = || b.expect("the operation has two arguments");
    let bit = |value: bool| BigUint::from(u32::from(value));
    if matches!(op, Op::Udiv | Op::Urem | Op::Sdiv | Op::Srem) && *second() == BigUint::ZERO {
        return match op {
            Op::Udiv => ones(width),
            Op::Sdiv if a.bit(u64::from(width) - 1) => BigUint::from(1u32),
            Op::Sdiv => ones(width),
            _ => a.clone(),
        };
    }
    match op {
        Op::Add => cut(a + second(), width),
        Op::Mul => cut(a * second(), width),
        // Inside a normal form, more than two values can be joined.
        Op::And => args.iter().fold(ones(width), |all, &(part, _)| all & part),
        Op::Or => a | second(),
        Op::Xor => a ^ second(),
        Op::Not => ones(width) ^ a,
        Op::Shl => cut(a << distance(second(), width), width),
        Op::Lshr => a >> distance(second(), width),
        Op::Ashr => wrap(&(signed(args[0]) >> distance(second(), width)), width),
        Op::Udiv => a / second(),
        Op::Urem => a % second(),
        Op::Sdiv => wrap(&(signed(args[0]) / signed(args[1])), width),
        Op::Srem => wrap(&(signed(args[0]) % signed(args[1])), width),
        Op::Eq => bit(a == second()),
        Op::Ult => bit(a < second()),
        Op::Slt => bit(signed(args[0]) < signed(args[1])),
        Op::Slice(low) => cut(a >> low, width),
        Op::Concat => args.iter().fold(BigUint::ZERO, |all, &(part, width)| (all << width) | part),
        Op::Sext => wrap(&signed(args[0]), width),
        Op::Ite => args[if a.bit(0) { 1 } else { 2 }].0.clone(),
        Op::Table { .. } => unreachable!("the table computes its own operations"),
    }
}

fn cut(value: BigUint, width: u32) -> BigUint {
    if value.bits() > u64::from(width) { value & ones(width) } else { value }
}

fn distance(by: &BigUint, width: u32) -> u32 {
    u32::try_from(by).unwrap_or(width).min(width)
}
