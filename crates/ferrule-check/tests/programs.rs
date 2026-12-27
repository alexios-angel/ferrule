//! Small programs that mean the same, and others that don't.

mod common;

use common::Language;
use ferrule_check::Facts;

fn tree(original: &str, proposed: &str) -> common::Answer {
    let c = Language::load("tree.k", "c");
    let answer = c.compare(original, &c, proposed, Facts::default(), &[]);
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
