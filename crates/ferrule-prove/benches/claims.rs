//! How long it takes to prove claims: `cargo bench -p ferrule-prove`.

use criterion::{Criterion, criterion_group, criterion_main};
use ferrule_engine::{Engine, Limits};
use ferrule_front::compile_with;
use ferrule_kore::Definition;
use ferrule_prove::{Answer, Options, prove};
use std::fs;
use std::path::Path;
use std::time::Duration;

fn claims(criterion: &mut Criterion) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/proofs");
    let read = |name: &str| fs::read_to_string(folder.join(name));
    let text = read("imp-loops.k").unwrap();
    let compiled = compile_with("imp-loops.k", &text, None, read).unwrap();
    let engine = Engine::new(Definition::from_kore("imp-loops.k", compiled.kore()).unwrap());
    let engine = engine.unwrap();
    let solver = std::env::var_os("FERRULE_Z3").unwrap_or_else(|| "z3".into());
    let limits = Limits { steps: u64::MAX, time: Duration::from_secs(60), memory: 1 << 30 };
    let options = Options { solver: Path::new(&solver), limits };
    criterion.bench_function("four claims about IMP", |bencher| {
        bencher.iter(|| {
            let (_, proofs) = prove(&engine, options, &mut || false);
            assert!(proofs.iter().all(|proof| matches!(proof.answer, Answer::Proved { .. })));
        });
    });
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(20);
    targets = claims
}
criterion_main!(benches);
