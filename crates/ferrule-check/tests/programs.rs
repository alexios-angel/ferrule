//! Small programs that mean the same, and others that don't.

mod common;

use common::Tree;
use ferrule_check::Facts;
use std::time::{Duration, Instant};

fn tree(original: &str, proposed: &str) -> common::Answer {
    let answer = Tree::load("c").compare(original, proposed, Facts::default(), &[]);
    println!("{answer:?}");
    answer
}

fn assert_same(original: &str, proposed: &str) {
    let answer = tree(original, proposed);
    assert!(matches!(answer, Ok(None)), "{answer:?}");
}

fn assert_different(original: &str, proposed: &str, what: &str) {
    match tree(original, proposed) {
        Ok(Some(seen)) if seen.what.contains(what) => {}
        answer => panic!("{answer:?}"),
    }
}

#[test]
fn arithmetic() {
    assert_same("uint32 f(uint32 a) { return a + a; }", "uint32 f(uint32 b) { return b * 2; }");
    assert_different(
        "uint32 f(uint32 a) { return a / 2; }",
        "uint32 f(uint32 a) { return a >> 2; }",
        "the result",
    );
}

/// Compares two programs, but stops once when Z3 has been busy for a while.
fn cut_short(c: &Tree, programs: [&str; 2]) -> common::Answer {
    // Only Z3 leaves so much time between two of these calls.
    let (mut before, mut stopped) = (Instant::now(), false);
    let mut stop_once = || {
        let is_slow = before.elapsed() > Duration::from_millis(45);
        before = Instant::now();
        is_slow && !std::mem::replace(&mut stopped, true)
    };
    let answer = c.compare_until(programs, Facts::default(), &[], &mut stop_once);
    println!("{answer:?}");
    assert!(stopped, "{programs:?}");
    answer
}

/// One part of these programs can't be settled, and Z3 needs long for another one. If it is stopped
/// there, the answer has to say so. It would be remembered otherwise, although another try can find an
/// input.
#[test]
fn an_answer_that_was_cut_short_says_so() {
    // SLOW asks for the two prime numbers of a product.
    let slow = "((uint64) a * (uint64) b == 1000000016000000063)";
    let c = Tree::load("c");
    for bodies in [
        ["g(OPEN); return 0;", "g(1); return SLOW;"],
        [
            "if (a == 1) { g(1); return OPEN; } return 0;",
            "if (a == 1) { g(1); return 1; } return SLOW;",
        ],
        ["*p = OPEN; *q = 0; return 0;", "*p = 1; *q = SLOW; return 0;"],
        // The proposed program ends in two ways: with a result, and undefined.
        ["return 1;", "return SLOW + 1 / OPEN;"],
        ["return 1;", "return OPEN / (1 - SLOW);"],
    ] {
        let [original, proposed] = bodies.map(|body| {
            let body = body.replace("OPEN", "(x * x + 1 != 0)").replace("SLOW", slow);
            let head = "int32 f(uint32 a, uint32 b, float64 x, int32* p, int32* q)";
            format!("extern 4096 void g(int32); {head} {{ {body} }}")
        });
        let answer = cut_short(&c, [&original, &proposed]);
        assert!(matches!(&answer, Err(why) if why.timed_out), "{answer:?} {bodies:?}");
    }
}

#[test]
fn a_direction() {
    let (strict, wrapping) = (
        "int32 f(int32 a) { return a + 1; }",
        "int32 f(int32 a) { return (int32) ((uint32) a + 1); }",
    );
    assert_same(strict, wrapping);
    assert_different(wrapping, strict, "undefined");
}

#[test]
fn memory_through_two_pointers() {
    let swap = "void f(int32* p, int32* q) { int32 t = *p; *p = *q; *q = t; }";
    assert_same(swap, "void f(int32* p, int32* q) { int32 t = *p; int32 u = *q; *p = u; *q = t; }");
    // This isn't the same if only some of the bytes are.
    let turned = "void f(int32* p, int32* q) { int32 t = *q; *q = *p; *p = t; }";
    assert_different(swap, turned, "the memory");
    let direct = "void f(int32* p, int32* q) { *p = *q; *q = *p; }";
    assert_different(swap, direct, "the memory");
}

#[test]
fn calls() {
    let externs = "extern 4096 int32 g(int32); extern 8192 void h(); ";
    let program = |body: &str| format!("{externs} int32 f(int32 a, int32* p) {{ {body} }}");
    let one = program("int32 x = g(a); h(); return x;");
    assert_same(&one, &program("int32 y = g(a); h(); return y + 0;"));
    assert_different(&one, &program("h(); return g(a);"), "the function that call 1 calls");
    assert_different(&one, &program("int32 x = g(a + 0); return x;"), "the number of calls");
    // The called function can change the memory.
    let reads = program("int32 x = *p; h(); return x;");
    assert_different(&reads, &program("h(); return *p;"), "the result");
}

#[test]
fn a_new_access_is_not_the_same() {
    let original = "int32 f(int32* p, int32 a) { if (a) return *p; return 0; }";
    let answer = tree(original, "int32 f(int32* p, int32 a) { int32 x = *p; return a ? x : 0; }");
    assert!(answer.unwrap_err().reason.contains("an address that the original doesn't use"));
}

#[test]
fn an_original_without_meaning_is_not_the_same() {
    let answer = tree("int32 f() { return 1 / 0; }", "int32 f() { return 1; }");
    assert!(answer.unwrap_err().reason.contains("undefined for every input"));
}
