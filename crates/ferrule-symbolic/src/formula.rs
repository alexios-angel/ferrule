//! Conditions on unknown values as formulas in SMT-LIB.

use crate::input::Input;
use crate::op::Op;
use crate::value::{Node, ValueId, Values};
use ferrule_smt::Query;
use num_bigint::BigUint;
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;
use std::sync::Arc;

/// A question for the solver, and what the numbers in its answer stand for.
pub(crate) struct Formula {
    pub(crate) query: Query,
    wanted: Vec<Wanted>,
}

enum Wanted {
    Input(Arc<str>),
    /// The address of a byte that was read, and the byte, which comes next.
    Address(Arc<str>),
    Byte,
}

/// What was declared so far.
struct Writer<'a> {
    values: &'a Values,
    text: String,
    memories: HashMap<Arc<str>, usize>,
    /// Operations that the solver knows nothing about, by their type and name.
    functions: BTreeSet<String>,
    wanted: Vec<Wanted>,
    names: Vec<String>,
}

/// Asks for an input for which all conditions hold.
pub(crate) fn formula(values: &Values, conditions: &[ValueId]) -> Formula {
    let mut writer = Writer {
        values,
        // Every kind of value here has a fixed size, which lets Z3 use its fastest way.
        text: "(set-logic QF_UFBVFP)\n".to_owned(),
        memories: HashMap::new(),
        functions: BTreeSet::new(),
        wanted: Vec::new(),
        names: Vec::new(),
    };
    for value in parts(values, conditions) {
        writer.define(value);
    }
    for condition in conditions {
        writeln!(writer.text, "(assert (= v{} #b1))", condition.0).expect(TO_STRING);
    }
    let query = Query { text: writer.text, wanted: writer.names };
    Formula { query, wanted: writer.wanted }
}

const TO_STRING: &str = "a string takes everything";

/// All values that these are made of, each after its own parts.
fn parts(values: &Values, roots: &[ValueId]) -> Vec<ValueId> {
    let mut done = std::collections::HashSet::new();
    let mut order = Vec::new();
    let mut open: Vec<(ValueId, bool)> = roots.iter().map(|&root| (root, false)).collect();
    while let Some((value, parts_done)) = open.pop() {
        if parts_done {
            order.push(value);
        } else if done.insert(value) {
            open.push((value, true));
            open.extend(values.parts_of(value).iter().map(|&part| (part, false)));
        }
    }
    order
}

impl Writer<'_> {
    fn define(&mut self, value: ValueId) {
        let width = self.values.width(value);
        let body = match self.values.node(value) {
            Node::Number(number) => literal(number, width),
            Node::Input(name) => {
                self.want(Wanted::Input(Arc::clone(name)), format!("v{}", value.0));
                writeln!(self.text, "(declare-const v{} (_ BitVec {width}))", value.0)
                    .expect(TO_STRING);
                return;
            }
            Node::Byte(memory, address) => {
                let byte = self.byte(memory, *address);
                self.want(Wanted::Address(Arc::clone(memory)), format!("v{}", address.0));
                self.want(Wanted::Byte, format!("v{}", value.0));
                byte
            }
            Node::Op(op, args) => self.operation(*op, width, args),
        };
        writeln!(self.text, "(define-fun v{} () (_ BitVec {width}) {body})", value.0)
            .expect(TO_STRING);
    }

    fn want(&mut self, wanted: Wanted, name: String) {
        self.wanted.push(wanted);
        self.names.push(name);
    }

    fn byte(&mut self, memory: &Arc<str>, address: ValueId) -> String {
        let next = self.memories.len();
        let number = *self.memories.entry(Arc::clone(memory)).or_insert(next);
        if number == next {
            let width = self.values.width(address);
            writeln!(self.text, "(declare-fun m{number} ((_ BitVec {width})) (_ BitVec 8))")
                .expect(TO_STRING);
        }
        format!("(m{number} v{})", address.0)
    }

    fn operation(&mut self, op: Op, width: u32, args: &[ValueId]) -> String {
        let all = args.iter().map(|arg| format!("v{}", arg.0)).collect::<Vec<_>>().join(" ");
        let own = self.values.width(args[0]);
        let test = |name: &str| format!("(ite ({name} {all}) #b1 #b0)");
        let name = match op {
            Op::Add => "bvadd",
            Op::Mul => "bvmul",
            Op::And => "bvand",
            Op::Or => "bvor",
            Op::Xor => "bvxor",
            Op::Not => "bvnot",
            Op::Shl => "bvshl",
            Op::Lshr => "bvlshr",
            Op::Ashr => "bvashr",
            Op::Udiv => "bvudiv",
            Op::Urem => "bvurem",
            Op::Sdiv => "bvsdiv",
            Op::Srem => "bvsrem",
            Op::Concat => "concat",
            Op::Eq => return test("="),
            Op::Ult => return test("bvult"),
            Op::Slt => return test("bvslt"),
            Op::Slice(low) => return format!("((_ extract {} {low}) {all})", low + width - 1),
            Op::Sext => return format!("((_ sign_extend {}) {all})", width - own),
            Op::Ite => {
                return format!("(ite (= v{} #b1) v{} v{})", args[0].0, args[1].0, args[2].0);
            }
            Op::Table { builtin, number, .. } => {
                return self.in_table(builtin.hook, number, width, args);
            }
        };
        format!("({name} {all})")
    }

    /// Comparisons of floats and counting bits have a meaning for the solver. Of everything else it
    /// only knows that the same arguments give the same result.
    fn in_table(
        &mut self,
        hook: &str,
        number: Option<u32>,
        width: u32,
        args: &[ValueId],
    ) -> String {
        let own = self.values.width(args[0]);
        let is_common = matches!(own, 32 | 64);
        let floats: Vec<String> = args.iter().map(|arg| as_float(*arg, own)).collect();
        let floats = floats.join(" ");
        match hook {
            "BITS.feq" if is_common => return format!("(ite (fp.eq {floats}) #b1 #b0)"),
            "BITS.flt" if is_common => return format!("(ite (fp.lt {floats}) #b1 #b0)"),
            "BITS.fle" if is_common => return format!("(ite (fp.leq {floats}) #b1 #b0)"),
            "BITS.fnan" if is_common => return format!("(ite (fp.isNaN {floats}) #b1 #b0)"),
            "BITS.popcount" | "BITS.lzcount" => return count_bits(hook, args[0], width),
            _ => {}
        }
        let types: Vec<String> =
            args.iter().map(|&arg| format!("(_ BitVec {})", self.values.width(arg))).collect();
        let name = format!("|{hook}/{}/{}|", types.join(""), number.unwrap_or(0));
        if self.functions.insert(name.clone()) {
            let types = types.join(" ");
            writeln!(self.text, "(declare-fun {name} ({types}) (_ BitVec {width}))")
                .expect(TO_STRING);
        }
        let all = args.iter().map(|arg| format!("v{}", arg.0)).collect::<Vec<_>>().join(" ");
        format!("({name} {all})")
    }
}

fn as_float(value: ValueId, width: u32) -> String {
    let (exponent, digits) = if width == 32 { (8, 24) } else { (11, 53) };
    format!("((_ to_fp {exponent} {digits}) v{})", value.0)
}

fn count_bits(hook: &str, value: ValueId, width: u32) -> String {
    let number = |number: u32| literal(&number.into(), width);
    let bit = |at: u32| format!("(= ((_ extract {at} {at}) v{}) #b1)", value.0);
    let start = if hook == "BITS.popcount" { 0 } else { width };
    let mut all = number(start);
    for at in 0..width {
        all = match hook {
            "BITS.popcount" => {
                format!("(bvadd (ite {} {} {}) {all})", bit(at), number(1), number(0))
            }
            // The highest bit that is set comes last, and so decides.
            _ => format!("(ite {} {} {all})", bit(at), number(width - 1 - at)),
        };
    }
    all
}

fn literal(number: &BigUint, width: u32) -> String {
    format!("(_ bv{number} {width})")
}

impl Formula {
    /// The input that the solver has found.
    pub(crate) fn input(&self, numbers: &[BigUint]) -> Input {
        let mut input = Input::default();
        for (at, wanted) in self.wanted.iter().enumerate() {
            match wanted {
                Wanted::Input(name) => {
                    input.values.insert(Arc::clone(name), numbers[at].clone());
                }
                Wanted::Address(memory) => {
                    let byte = u8::try_from(&numbers[at + 1]).expect("a byte has 8 bits");
                    let bytes = input.bytes.entry(Arc::clone(memory)).or_default();
                    bytes.insert(numbers[at].clone(), byte);
                }
                Wanted::Byte => {}
            }
        }
        input
    }
}
