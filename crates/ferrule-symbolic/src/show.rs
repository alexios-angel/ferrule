//! Prints values the way a person would write them in C.
//!
//! A value can have been computed in a roundabout way. If a short formula has the same normal form,
//! that one is printed.

use crate::op::Op;
use crate::value::{Node, ValueId, Values};
use num_bigint::BigUint;
use std::collections::HashMap;
use std::sync::Arc;

/// Short formulas are looked for if a value depends on at most this many others.
const MOST_ATOMS: usize = 4;

/// A formula gets cut off here. Nobody reads a longer one.
const LONGEST: usize = 2000;

pub(crate) struct Printer<'a> {
    values: &'a mut Values,
    done: HashMap<ValueId, String>,
}

impl<'a> Printer<'a> {
    pub(crate) fn new(values: &'a mut Values) -> Printer<'a> {
        Printer { values, done: HashMap::new() }
    }

    pub(crate) fn print(&mut self, value: ValueId) -> String {
        let text = self.inner(value);
        text.strip_prefix('(')
            .and_then(|text| text.strip_suffix(')'))
            .filter(|inside| is_balanced(inside))
            .map_or(text.clone(), str::to_owned)
    }

    /// Conditions that all have to hold.
    pub(crate) fn conditions(&mut self, values: &[ValueId]) -> String {
        match values {
            [] => "always".to_owned(),
            &[one] => self.print(one),
            _ => values.iter().map(|&one| self.inner(one)).collect::<Vec<_>>().join(" && "),
        }
    }

    /// The formula with brackets around it, if it needs some inside of another one.
    fn inner(&mut self, value: ValueId) -> String {
        if let Some(text) = self.done.get(&value) {
            return text.clone();
        }
        let mut text = stacker::maybe_grow(1 << 16, 1 << 20, || {
            let short = self.short(value).or_else(|| self.as_sum(value));
            short.unwrap_or_else(|| self.as_made(value))
        });
        if text.len() > LONGEST {
            text = "(…)".to_owned();
        }
        self.done.insert(value, text.clone());
        text
    }

    /// A formula of one operation on what the value depends on.
    fn short(&mut self, value: ValueId) -> Option<String> {
        let polynomial = Arc::clone(self.values.polynomial(value));
        if self.values.as_number(value).is_some() || polynomial.terms.len() < 2 {
            return None;
        }
        let mut atoms: Vec<ValueId> = Vec::new();
        for &atom in polynomial.terms.keys().flatten() {
            match self.values.node(atom) {
                Node::Op(Op::And, args) => atoms.extend(args.iter().copied()),
                _ => atoms.push(atom),
            }
        }
        atoms.sort_unstable();
        atoms.dedup();
        atoms.retain(|&atom| self.values.width(atom) == self.values.width(value) && atom != value);
        if atoms.len() > MOST_ATOMS {
            return None;
        }
        let of_one = atoms.iter().find_map(|&a| self.of_one(value, a));
        of_one.or_else(|| {
            let mut pairs = atoms.iter().enumerate();
            pairs.find_map(|(at, &a)| {
                atoms[at + 1..].iter().find_map(|&b| self.of_two(polynomial.width, value, a, b))
            })
        })
    }

    fn of_one(&mut self, value: ValueId, a: ValueId) -> Option<String> {
        if self.values.not(a) == value {
            return Some(self.opposite(a));
        }
        let zero = self.values.small(self.values.width(value), 0);
        (self.values.minus(zero, a) == value).then(|| format!("-{}", self.inner(a)))
    }

    /// `a + 2*b - 3`, unless it is only one thing.
    fn as_sum(&mut self, value: ValueId) -> Option<String> {
        let polynomial = Arc::clone(self.values.polynomial(value));
        let width = polynomial.width;
        let is_sum = polynomial.terms.len() > 1 || polynomial.terms.values().any(|n| n.bits() > 1);
        if !is_sum || width == 1 || self.values.as_number(value).is_some() {
            return None;
        }
        let mut text = String::new();
        // The number comes last.
        for (product, factor) in polynomial.terms.iter().rev() {
            let (is_negative, size) = size(factor, width);
            text.push_str(match (text.is_empty(), is_negative) {
                (true, false) => "",
                (true, true) => "-",
                (false, false) => " + ",
                (false, true) => " - ",
            });
            let mut factors: Vec<String> = product.iter().map(|&part| self.inner(part)).collect();
            if factors.is_empty() || size.bits() > 1 {
                factors.insert(0, print_number(&size, width));
            }
            text.push_str(&factors.join("*"));
        }
        Some(format!("({text})"))
    }

    fn of_two(&mut self, width: u32, value: ValueId, a: ValueId, b: ValueId) -> Option<String> {
        for (op, sign) in
            [(Op::Add, "+"), (Op::Xor, "^"), (Op::Or, "|"), (Op::And, "&"), (Op::Mul, "*")]
        {
            if self.values.apply(op, width, &[a, b]) == value {
                return Some(format!("({} {sign} {})", self.inner(a), self.inner(b)));
            }
        }
        for (a, b) in [(a, b), (b, a)] {
            if self.values.minus(a, b) == value {
                return Some(format!("({} - {})", self.inner(a), self.inner(b)));
            }
        }
        None
    }

    fn as_made(&mut self, value: ValueId) -> String {
        let width = self.values.width(value);
        match self.values.node(value).clone() {
            Node::Number(number) => print_number(&number, width),
            Node::Input(name) => name.to_string(),
            Node::Byte(memory, address) => {
                format!("{}[{}, 1]", place_name(&memory), self.print(address))
            }
            Node::Op(op, args) => self.operation(op, width, &args),
        }
    }

    fn operation(&mut self, op: Op, width: u32, args: &[ValueId]) -> String {
        if matches!(op, Op::Concat)
            && let Some(text) = self.bytes_together(args)
        {
            return text;
        }
        if matches!(op, Op::Not) {
            return self.opposite(args[0]);
        }
        if matches!(op, Op::Concat) && self.values.as_number(args[0]) == Some(&BigUint::ZERO) {
            let rest = self.values.join(&args[1..]);
            return format!("(uint{width}){}", self.inner(rest));
        }
        let texts: Vec<String> = args.iter().map(|&arg| self.inner(arg)).collect();
        let sign = match op {
            Op::Add => "+",
            Op::Mul => "*",
            Op::And => "&",
            Op::Or => "|",
            Op::Xor => "^",
            Op::Shl => "<<",
            Op::Lshr => ">>",
            Op::Udiv => "/",
            Op::Urem => "%",
            Op::Eq => "==",
            Op::Ult => "<",
            // The sign of a value.
            Op::Slice(low) if width == 1 && low + 1 == self.values.width(args[0]) => {
                return format!("({} <s 0)", texts[0]);
            }
            Op::Slt => "<s",
            Op::Ite => return format!("({} ? {} : {})", texts[0], texts[1], texts[2]),
            Op::Slice(0) => return format!("(uint{width}){}", texts[0]),
            Op::Slice(low) => return format!("(uint{width})({} >> {low})", texts[0]),
            Op::Sext => return format!("(int{width}){}", texts[0]),
            Op::Ashr | Op::Sdiv | Op::Srem | Op::Not | Op::Concat | Op::Table { .. } => {
                let name = op.name().trim_start_matches("BITS.");
                return format!("{name}({})", texts.join(", "));
            }
        };
        format!("({})", texts.join(&format!(" {sign} ")))
    }

    fn opposite(&mut self, value: ValueId) -> String {
        match self.values.node(value).clone() {
            Node::Op(Op::Eq, args) => {
                format!("({} != {})", self.inner(args[0]), self.inner(args[1]))
            }
            Node::Op(op @ (Op::Ult | Op::Slt), args) => {
                let sign = if matches!(op, Op::Ult) { ">=" } else { ">=s" };
                format!("({} {sign} {})", self.inner(args[0]), self.inner(args[1]))
            }
            Node::Op(Op::Slice(low), args)
                if self.values.width(value) == 1 && low + 1 == self.values.width(args[0]) =>
            {
                format!("({} >=s 0)", self.inner(args[0]))
            }
            _ if self.values.width(value) == 1 => format!("!{}", self.inner(value)),
            _ => format!("~{}", self.inner(value)),
        }
    }

    /// Bytes next to each other in the memory as one place.
    fn bytes_together(&mut self, parts: &[ValueId]) -> Option<String> {
        let Node::Byte(memory, _) = self.values.node(*parts.first()?) else { return None };
        let memory = Arc::clone(memory);
        let mut addresses = Vec::new();
        for &part in parts {
            match self.values.node(part) {
                Node::Byte(own, address) if *own == memory => addresses.push(*address),
                _ => return None,
            }
        }
        let mut name = "big ";
        if !self.are_in_order(&addresses) {
            name = "";
            addresses.reverse();
        }
        self.are_in_order(&addresses).then(|| {
            let place = self.print(addresses[0]);
            format!("{name}{}[{place}, {}]", place_name(&memory), addresses.len())
        })
    }

    /// Whether each address comes right after the one before.
    fn are_in_order(&mut self, addresses: &[ValueId]) -> bool {
        addresses.windows(2).all(|pair| {
            let one = self.values.small(self.values.width(pair[0]), 1);
            self.values.plus(pair[0], one) == pair[1]
        })
    }
}

/// Whether a factor stands for a negative number, and how far from 0 that is.
fn size(factor: &BigUint, width: u32) -> (bool, BigUint) {
    let is_negative = *factor > BigUint::from(1u32) << (width - 1);
    let opposite = || (BigUint::from(1u32) << width) - factor;
    (is_negative, if is_negative { opposite() } else { factor.clone() })
}

fn place_name(memory: &str) -> &str {
    if memory == "registers" { "register" } else { memory }
}

/// Small numbers in decimals, others in hexadecimal digits, and those just below zero as such.
fn print_number(number: &BigUint, width: u32) -> String {
    let negative = (BigUint::from(1u32) << width) - number;
    if width > 1 && negative <= BigUint::from(256u32) && *number > BigUint::from(256u32) {
        return format!("-{negative}");
    }
    if *number < BigUint::from(1024u32) { number.to_string() } else { format!("{number:#x}") }
}

fn is_balanced(text: &str) -> bool {
    let mut depth = 0;
    for letter in text.chars() {
        match letter {
            '(' => depth += 1,
            ')' if depth == 0 => return false,
            ')' => depth -= 1,
            _ => {}
        }
    }
    depth == 0
}
