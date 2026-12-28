//! Taking values apart, putting them together and making them wider.

use super::form::Polynomial;
use super::{Node, ValueId, Values};
use crate::op::{Op, ones};
use std::sync::Arc;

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

    pub(super) fn slice(&mut self, width: u32, value: ValueId, low: u32) -> ValueId {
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

    pub(super) fn concat(&mut self, width: u32, parts: &[ValueId]) -> ValueId {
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
    pub(super) fn flat_parts(&mut self, parts: &[ValueId]) -> Vec<ValueId> {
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

    pub(super) fn extend_sign(&mut self, width: u32, value: ValueId) -> ValueId {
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
