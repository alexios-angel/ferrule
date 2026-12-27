//! How long questions about unknown inputs take: `cargo bench -p ferrule-symbolic`.

#[path = "../tests/common/mod.rs"]
mod common;

use common::Language;
use criterion::{Criterion, criterion_group, criterion_main};
use ferrule_symbolic::Always;

const OPAQUE: &str = "uint32 f(uint32 a, uint32 b) { return (a * (a + 1) & 1) == 0 || b == 7; }";
const MIXED: &str = "uint64 f(uint64 a, uint64 b) { return (a ^ b) + 2 * (a & b) == a + b; }";
const FOR_Z3: &str = "uint32 f(uint32 a, uint32 b) { return a > b || b - a <= b; }";
const SWAP: &str = "void f(uint32* p, uint32* q) { uint32 t = *p; *p = *q; *q = t; }";
const JUMP: &str = "watch(block(0, 0 |-> instruction(
    ListItem(INT_AND(unique(0, 8), register(0, 8), const(3, 8)))
    ListItem(INT_MULT(unique(8, 8), unique(0, 8), const(4, 8)))
    ListItem(INT_ADD(unique(16, 8), unique(8, 8), const(4096, 8)))
    ListItem(BRANCHIND(unique(16, 8))), 4)), unique(16, 8))";

/// Twelve choices in a row, so 4,096 ways to go.
fn branches() -> String {
    let choice =
        |bit: u32| format!("if (a & {}) x = x + b * {bit}; else x = x ^ {bit}; ", 1 << bit);
    let body: String = (0..12).map(choice).collect();
    format!("uint32 f(uint32 a, uint32 b) {{ uint32 x = 0; {body} return x; }}")
}

fn questions(criterion: &mut Criterion) {
    let (tree, pcode) = (Language::load("tree.k"), Language::load("pcode.k"));
    let mut group = criterion.benchmark_group("question");
    for (name, program) in [("opaque", OPAQUE), ("mixed arithmetic", MIXED), ("for Z3", FOR_Z3)] {
        let ask = || tree.ask(program, |asked| asked.always(&mut || false)).unwrap();
        assert_eq!(ask(), Always::Yes, "{name}");
        group.bench_function(name, |bencher| bencher.iter(ask));
    }
    let jump = || pcode.ask(JUMP, |asked| asked.values(64, &mut || false)).unwrap();
    assert_eq!(jump().len(), 4);
    group.bench_function("jump targets", |bencher| bencher.iter(jump));
    let branches = branches();
    for (name, program, cases) in [("pointers", SWAP, 8), ("12 branches", &*branches, 1)] {
        let ask = || tree.ask(program, |asked| asked.summarize(&mut || false)).unwrap();
        assert_eq!(ask().len(), cases, "{name}");
        group.bench_function(name, |bencher| bencher.iter(ask));
    }
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(20);
    targets = questions
}
criterion_main!(benches);
