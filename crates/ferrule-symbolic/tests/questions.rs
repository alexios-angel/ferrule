//! Questions about small programs in p-code and in the tree.

mod common;

use common::Language;
use ferrule_symbolic::{Always, Case, GaveUp};
use std::sync::LazyLock;

impl Language {
    fn always(&self, program: &str) -> Result<bool, GaveUp> {
        self.ask(program, |asked| asked.always(&mut || false)).map(|answer| answer == Always::Yes)
    }

    fn values(&self, program: &str) -> Result<Vec<u64>, GaveUp> {
        let found = self.ask(program, |asked| asked.values(16, &mut || false))?;
        Ok(found.keys().map(|number| u64::try_from(number).unwrap()).collect())
    }

    fn summary(&self, program: &str) -> Vec<Case> {
        self.ask(program, |asked| asked.summarize(&mut || false)).unwrap()
    }
}

static TREE: LazyLock<Language> = LazyLock::new(|| Language::load("tree.k"));
static PCODE: LazyLock<Language> = LazyLock::new(|| Language::load("pcode.k"));

fn ends(cases: &[Case]) -> Vec<(&str, &str)> {
    cases.iter().map(|case| (case.when.as_str(), case.end.as_str())).collect()
}

fn writes(case: &Case) -> Vec<(&str, &str)> {
    case.writes.iter().map(|(place, value)| (place.as_str(), value.as_str())).collect()
}

#[test]
fn a_tree_is_worked_out() {
    let cases = TREE.summary("uint32 f(uint32 a, uint32 b) { return (a ^ b) + 2 * (a & b); }");
    assert_eq!(ends(&cases), [("always", "returned(a0 + a1)")]);
    let cases = TREE.summary("int32 f(int32 a) { if (a < 0) return -a; return a; }");
    let lowest = "((a0 <s 0) & (((int33)a0 + (int33)(-a0)) == 0)) | (a0 >=s 0)";
    let overflow = "(a0 <s 0) && (((int33)a0 + (int33)(-a0)) != 0)";
    let expected = [
        (lowest, "returned((a0 <s 0) ? (-a0) : a0)"),
        (overflow, "undefined(\"a signed overflow\")"),
    ];
    assert_eq!(ends(&cases), expected);
}

#[test]
fn conditions_that_always_hold() {
    // x * (x + 1) is even.
    let always = "uint32 f(uint32 a) { return (a * (a + 1) & 1) == 0; }";
    assert_eq!(TREE.always(always), Ok(true));
    assert_eq!(TREE.always("uint32 f(uint32 a) { return a != 77777; }"), Ok(false));
}

#[test]
fn values_of_a_jump_target() {
    let block = "block(0, 0 |-> instruction(
        ListItem(INT_AND(unique(0, 8), register(0, 8), const(3, 8)))
        ListItem(INT_MULT(unique(8, 8), unique(0, 8), const(4, 8)))
        ListItem(INT_ADD(unique(16, 8), unique(8, 8), const(4096, 8)))
        ListItem(BRANCHIND(unique(16, 8))), 4))";
    let watched = format!("watch({block}, unique(16, 8))");
    assert_eq!(PCODE.values(&watched), Ok(vec![4096, 4100, 4104, 4108]));
}

/// An infinity has the same exponent as a NaN, and nothing after it.
#[test]
fn a_nan_is_no_infinity() {
    let is_kind = |after: &str| {
        PCODE.always(&format!(
            "watch(block(0, 0 |-> instruction(
                ListItem(INT_LEFT(unique(0, 8), register(0, 8), const(1, 1)))
                ListItem(INT_EQUAL(unique(8, 1), unique(0, 8), const(18437736874454810624, 8)))
                ListItem(FLOAT_NAN(unique(9, 1), register(0, 8)))
                ListItem(BOOL_AND(unique(10, 1), unique(8, 1), unique(9, 1)))
                ListItem(BOOL_NEGATE(unique(11, 1), unique(10, 1)))
                ListItem({after}), 4)), unique(12, 1))"
        ))
    };
    assert_eq!(is_kind("COPY(unique(12, 1), unique(11, 1))"), Ok(true));
    assert_eq!(is_kind("BOOL_NEGATE(unique(12, 1), unique(9, 1))"), Ok(false));
}

#[test]
fn a_jump_goes_to_each_of_its_targets() {
    // return RDI & 1 ? 5 : 7, where the address to go to is computed.
    let function = "function(0, 0 |-> instruction(
            ListItem(INT_AND(unique(0, 8), register(56, 8), const(1, 8)))
            ListItem(INT_MULT(unique(0, 8), unique(0, 8), const(8, 8)))
            ListItem(INT_ADD(unique(0, 8), unique(0, 8), const(16, 8)))
            ListItem(BRANCHIND(unique(0, 8))), 8)
        16 |-> instruction(ListItem(COPY(register(0, 4), const(7, 4))), 32)
        24 |-> instruction(ListItem(COPY(register(0, 4), const(5, 4))), 32)
        32 |-> instruction(
            ListItem(LOAD(unique(0, 8), \"ram\", register(32, 8)))
            ListItem(INT_ADD(register(32, 8), register(32, 8), const(8, 8)))
            ListItem(RETURN(unique(0, 8))), 40),
        interface(ListItem(register(56, 8)), register(0, 4), register(32, 8), stack(0, 8), 8, .List),
        .Map)";
    assert_eq!(PCODE.values(function), Ok(vec![5, 7]));
    let cases = PCODE.summary(function);
    let expected = [("always", "returned((uint1)a0 ? 5 : 7)")];
    assert_eq!(ends(&cases), expected);
}

/// Nobody can look at each place where it could go on.
#[test]
fn a_jump_to_anywhere_is_named_in_the_reason() {
    let function = "function(0, 0 |-> instruction(
            ListItem(INT_ADD(unique(0, 8), register(56, 8), const(8, 8)))
            ListItem(BRANCHIND(unique(0, 8))), 8),
        interface(ListItem(register(56, 8)), register(0, 4), register(32, 8), stack(0, 8), 8, .List),
        .Map)";
    let why = PCODE.values(function).unwrap_err().reason;
    let expected = "something takes more than 64 values, which decide how this goes on: \
        (uint65)(a0 + 8):Int in_keys(0 |-> instruction(ListItem(INT_ADD(unique(0, 8), ";
    assert!(why.starts_with(expected), "{why}");
}

#[test]
fn branches_come_together_again() {
    let mut body = String::from("uint32 x = 0; ");
    for bit in 0..12 {
        body += &format!("if (a & {}) x = x + b * {}; else x = x ^ {}; ", 1 << bit, 1 << bit, bit);
    }
    let cases = TREE.summary(&format!("uint32 f(uint32 a, uint32 b) {{ {body} return x; }}"));
    assert_eq!(cases.len(), 1);
}

#[test]
fn pointers() {
    let swap = "void f(uint32* p, uint32* q) { uint32 t = *p; *p = *q; *q = t; }";
    let cases = TREE.summary(swap);
    // One case for each way in which two places of 4 bytes can overlap, and one if they don't.
    assert_eq!(cases.len(), 8);
    assert_eq!(cases[0].when, "!(((a0 - a1) < 4) | ((a1 - a0) < 4))");
    let written = [("memory[a0, 4]", "memory[a1, 4]"), ("memory[a1, 4]", "memory[a0, 4]")];
    assert_eq!(writes(&cases[0]), written);
    assert!(cases[7].when.ends_with("(a0 == a1)"));
    assert_eq!(writes(&cases[7]), [("memory[a1, 4]", "memory[a1, 4]")]);
    let block = "block(0, 0 |-> instruction(
        ListItem(STORE(\"ram\", register(0, 8), register(8, 4)))
        ListItem(LOAD(register(16, 2), \"ram\", register(0, 8)))
        ListItem(INT_ZEXT(register(24, 8), register(16, 2))), 4))";
    let cases = PCODE.summary(block);
    assert_eq!(ends(&cases), [("always", "returned")]);
    let expected = [
        ("memory[register[0, 8], 4]", "register[8, 4]"),
        ("register[16, 2]", "register[8, 2]"),
        ("register[24, 8]", "(uint64)register[8, 2]"),
    ];
    assert_eq!(writes(&cases[0]), expected);
}

/// True, but Z3 needs too many steps to find that out.
const TWO_REMAINDERS: &str = "uint64 f(uint64 a) { return a % 15 % 5 == a % 5; }";

/// Whether a program always returns something true, and which rules that relies on.
fn with_rule(rule: &str, program: &str) -> (Result<Always, String>, usize) {
    let language = Language::with_rules("tree.k", rule);
    language.ask(program, |asked| {
        let answer = asked.always(&mut || false).map_err(|why| why.reason);
        (answer, asked.trusted.len())
    })
}

#[test]
fn simplification_rules_are_proved_or_trusted() {
    let rule = |rest: &str| {
        format!(
            "rule (A %uBits B) %uBits C => A %uBits C
             requires B ==Bits 15p64 andBool C ==Bits 5p64 {rest}\n"
        )
    };
    // Z3 can't do it alone, nor can it prove the rule. So the author has to vouch for it.
    let (answer, trusted) = with_rule("", TWO_REMAINDERS);
    assert!(answer.unwrap_err().contains("Z3 has reached its limit"));
    assert_eq!(trusted, 0);
    let (answer, trusted) = with_rule(&rule("[simplification]"), TWO_REMAINDERS);
    let reason = answer.unwrap_err();
    assert!(reason.contains("tree.k:") && reason.contains("Z3 has reached its limit"), "{reason}");
    assert_eq!(trusted, 0);
    assert_eq!(with_rule(&rule("[simplification, trusted]"), TWO_REMAINDERS), (Ok(Always::Yes), 1));
}

#[test]
fn a_rule_that_is_not_right_gives_no_answer() {
    let wrong = "rule A *Bits A => A [simplification]\n";
    let (answer, _) = with_rule(wrong, "uint32 f(uint32 a) { return a * a == a; }");
    assert!(answer.unwrap_err().ends_with("its two sides aren't always equal"));
    let undefined = "rule (A /uBits B) *Bits B => A -Bits (A %uBits B) [simplification]\n";
    let program = "uint32 f(uint32 a, uint32 b) { return (a / b) * b + a % b == a; }";
    let (answer, _) = with_rule(undefined, program);
    assert!(answer.unwrap_err().ends_with("one of its sides may have no value"));
    let unsupported = "rule zeros(M:Map) => zeros(.Map) [simplification, trusted]\n";
    let (answer, _) = with_rule(unsupported, TWO_REMAINDERS);
    let reason = answer.unwrap_err();
    assert!(reason.contains("isn't supported: it uses"), "{reason}");
}

#[test]
fn a_simplification_rule_says_when_it_fits() {
    let program = "uint32 f(uint32 a, uint32 b) { return (a * b) + 1 != 0; }";
    let used = |attributes: &str| {
        // Nobody can prove this, so it is seen whether it was used.
        let rule = format!("rule A *Bits B => bits(0, width(A)) [simplification, {attributes}]\n");
        with_rule(&rule, program).1 == 1
    };
    assert!(used("trusted"));
    assert!(used("trusted, symbolic"));
    assert!(used("trusted, symbolic(B)"));
    assert!(!used("trusted, concrete"));
    assert!(!used("trusted, concrete(A)"));
}

#[test]
fn rules_that_undo_each_other_come_to_an_end() {
    let swap = "rule A *Bits B => B *Bits A [simplification]\n";
    let program = "uint32 f(uint32 a, uint32 b) { return a * b - b * a == 0; }";
    assert_eq!(with_rule(swap, program), (Ok(Always::Yes), 0));
}
