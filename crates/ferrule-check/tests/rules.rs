//! Rewrite rules that are right, and others that look right.

mod common;

use common::Language;

/// Language, code before, code after, conditions.
type Rule = (&'static str, &'static str, &'static str, &'static str);

const RIGHT: &[Rule] = &[
    ("java", "A:int32 * 2", "A:int32 << 1", ""),
    ("c", "A:uint32 * 8", "A:uint32 << 3", ""),
    ("c", "A:uint32 % 16", "A:uint32 & 15", ""),
    (
        "c",
        "(A:uint32 ^ B:uint32) + 2 * (A:uint32 & B:uint32)",
        "A:uint32 + B:uint32",
        "pure(A), pure(B)",
    ),
    ("c", "!(A:int32 < B:int32)", "A:int32 >= B:int32", "pure(A), pure(B)"),
    ("c", "if (!C:Exp) S:Stmt else T:Stmt", "if (C:Exp) T:Stmt else S:Stmt", ""),
    ("c", "x = A:int32; return x;", "return A:int32;", "x:int32"),
    ("c", "if (C:Exp) return true; else return false;", "return C:Exp != 0;", "C:int32"),
    ("c", "A:int32 / 2", "A:int32 >> 1", "pure(A), A >= 0"),
    ("c-wrapv", "-A:int32", "~A:int32 + 1", ""),
    ("rust", "A:uint8 *% 3", "(A:uint8 << 1) +% A:uint8", "pure(A)"),
    ("c", "if (C:int32) { S:Stmt T:Stmt } else T:Stmt", "if (C:int32) S:Stmt T:Stmt", ""),
];

/// The same, with what an answer has to talk about.
const WRONG: &[(Rule, &str)] = &[
    (("c", "A:int32 * 2", "A:int32 << 1", ""), "undefined"),
    // S can change what C reads.
    (
        (
            "c",
            "S:Stmt if (C:bool) T:Stmt",
            "if (C:bool) { S:Stmt T:Stmt } else S:Stmt",
            "total(C), pure(C)",
        ),
        "call 2",
    ),
    (("c", "A:int32 / 2", "A:int32 >> 1", "pure(A)"), "argument"),
    (("c", "A:int32 % 8", "A:int32 & 7", ""), "argument 1 of call 2"),
    (("c", "A:bool && B:bool", "B:bool && A:bool", "pure(A), pure(B)"), "undefined"),
    (("c", "0", "A:int32 - A:int32", "pure(A)"), "undefined"),
    (("java", "A:int32 + A:int32", "2 * A:int32", ""), "call"),
    (
        ("c", "(A:int32 + B:int32) - B:int32", "A:int32 +  0 * (B:int32 + 1)", "pure(A), pure(B)"),
        "undefined",
    ),
    (
        ("java", "!(A:float64 < B:float64)", "A:float64 >= B:float64", "pure(A), pure(B)"),
        "argument",
    ),
    (("c", "A:uint8 + B:uint8", "(uint8) (A:uint8 + B:uint8)", "pure(A), pure(B)"), "argument"),
    (("c", "if (C:int32) S:Stmt else T:Stmt", "if (C:int32) T:Stmt else S:Stmt", ""), "call 2"),
    (("c", "x = A:int32; S:Stmt", "S:Stmt x = A:int32;", "x:int32, pure(A)"), "call"),
    (("c", "A:int32 < B:int32", "A:int32 - B:int32 < 0", "pure(A), pure(B)"), "undefined"),
    (("c-wrapv", "A:int32 < B:int32", "A:int32 - B:int32 < 0", "pure(A), pure(B)"), "argument"),
];

#[test]
fn right_rules_are_accepted() {
    let mut wrong = Vec::new();
    for &(language, before, after, requires) in RIGHT {
        let answer = Language::load("tree.k", language).rule(before, after, requires);
        if !matches!(answer, Ok(None)) {
            wrong.push(format!("{language}: {before} -> {after}: {answer:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn wrong_rules_are_refused_with_an_input() {
    let mut wrong = Vec::new();
    for &((language, before, after, requires), what) in WRONG {
        let answer = Language::load("tree.k", language).rule(before, after, requires);
        match &answer {
            Ok(Some(seen)) if seen.what.contains(what) => {
                println!("{before} -> {after}\n  {seen:?}")
            }
            _ => wrong.push(format!("{language}: {before} -> {after}: {answer:?}")),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// C doesn't say which side comes first, so nobody knows what the old code does if both sides call
/// something.
#[test]
fn a_rule_that_is_not_settled_is_not_right() {
    let answer = Language::load("tree.k", "c").rule("A:int32 + B:int32", "B:int32 + A:int32", "");
    println!("{answer:?}");
    assert!(answer.unwrap_err().reason.contains("isn't specified"));
}
