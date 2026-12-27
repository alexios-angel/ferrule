//! How long it takes to compare two programs or to check a rule: `cargo bench -p ferrule-check`.

#[path = "../tests/common/mod.rs"]
mod common;

use common::{Answer, Language};
use criterion::{Criterion, criterion_group, criterion_main};
use ferrule_check::Facts;

/// Name, original, proposed, whether they are the same.
const PROGRAMS: &[(&str, &str, &str, bool)] = &[
    (
        "same, by arithmetic",
        "uint32 f(uint32 a, uint32 b) { return (a ^ b) + 2 * (a & b); }",
        "uint32 f(uint32 a, uint32 b) { return a + b; }",
        true,
    ),
    (
        "same, a division as a product",
        "uint32 f(uint32 a) { return (uint32) (((uint64) a * 3435973837) >> 35); }",
        "uint32 f(uint32 a) { return a / 10; }",
        true,
    ),
    (
        "same, with calls and branches",
        "extern 4096 uint32 g(uint32); extern 8192 uint32 h(uint32);
         uint32 f(uint32 a) { uint32 x = g(a); if (x > a) return h(x) + 1; return x; }",
        "extern 4096 uint32 g(uint32); extern 8192 uint32 h(uint32);
         uint32 f(uint32 a) { uint32 x = g(a); if (x <= a) return x; return 1 + h(x); }",
        true,
    ),
    (
        "same, needs Z3",
        "uint32 f(uint32 a, uint32 b) { return a > b ? a : b; }",
        "uint32 f(uint32 a, uint32 b) { return b < a || a == b ? a : b; }",
        true,
    ),
    (
        "different for most inputs",
        "uint32 f(uint32 a, uint32 b) { return a + b; }",
        "uint32 f(uint32 a, uint32 b) { return a - b; }",
        false,
    ),
    (
        "different for one input",
        "uint32 f(uint32 a) { return a * (uint32) 2654435761 == 305419896 ? 1 : a; }",
        "uint32 f(uint32 a) { return a; }",
        false,
    ),
    (
        "same, with a loop",
        "uint32 f(uint32 n) { uint32 s = 0; @ 1 while (n != 0) { s += n; n--; } return s; }",
        "uint32 f(uint32 n) { uint32 s = 0; @ 1 for (; n > 0; n = n - 1) s = n + s; return s; }",
        true,
    ),
    (
        "different, with a loop",
        "uint32 f(uint32 n) { uint32 s = 0; @ 1 while (n != 0) { s += n; n--; } return s; }",
        "uint32 f(uint32 n) { uint32 s = 0; @ 1 while (n != 0) { n--; s += n; } return s; }",
        false,
    ),
];

fn is_same(answer: Answer) -> bool {
    answer.expect("this can be answered").is_none()
}

fn answers(criterion: &mut Criterion) {
    let tree = Language::load("tree.k", "c");
    let mut group = criterion.benchmark_group("answer");
    for &(name, original, proposed, same) in PROGRAMS {
        let ask = || is_same(tree.compare(original, &tree, proposed, Facts::default(), &[[1, 1]]));
        assert_eq!(ask(), same, "{name}");
        group.bench_function(name, |bencher| bencher.iter(ask));
    }
    let right = || is_same(tree.rule("A:uint32 % 16", "A:uint32 & 15", ""));
    let wrong = || is_same(tree.rule("A:int32 / 2", "A:int32 >> 1", "pure(A)"));
    assert!(right() && !wrong());
    group.bench_function("a right rule", |bencher| bencher.iter(right));
    group.bench_function("a wrong rule", |bencher| bencher.iter(wrong));
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(20);
    targets = answers
}
criterion_main!(benches);
