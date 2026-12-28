//! How long it takes to prove claims: `cargo bench -p ferrule-prove`.

use criterion::{Criterion, criterion_group, criterion_main};
use ferrule_language::Language;
use ferrule_prove::{Answer, Options, prove};
use std::path::Path;

fn claims(criterion: &mut Criterion) {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/proofs/imp-loops.k");
    let language = Language::load(&file, None).unwrap();
    criterion.bench_function("four claims about IMP", |bencher| {
        bencher.iter(|| {
            let (_, proofs) = prove(&language.engine, Options::default(), &mut || false);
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
