//! How fast definitions are loaded and programs are run: `cargo bench -p ferrule-engine`.
//!
//! `tests/k/speed.py` runs the same programs with the real K as well.

#[path = "../tests/common/mod.rs"]
mod common;

use common::{LIMITS, engine, folder, read, store};
use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use ferrule_engine::Run;

/// The programs that add up the numbers from 1 to 100.
const LOOPS: [(&str, &str); 3] =
    [("imp", "sum.imp"), ("simple", "loop.simple"), ("kool", "loop.kool")];

fn run(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("run");
    for (language, program) in LOOPS {
        let engine = engine(language);
        let file = format!("results/{program}.start.kore");
        let start = read(&folder(language).join(file)).replace("\"100\"", "\"10000\"");
        let run = || -> Run {
            let store = &mut store(&engine);
            let start = engine.definition().parse_term(store, program, &start).unwrap();
            engine.run(store, start, u64::MAX, LIMITS, &mut || false).unwrap()
        };
        group.throughput(Throughput::Elements(run().steps));
        group.bench_function(language, |bencher| bencher.iter(run));
    }
}

fn load(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("load");
    for (language, _) in LOOPS {
        group.bench_function(language, |bencher| bencher.iter(|| engine(language)));
    }
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(20);
    targets = run, load
}
criterion_main!(benches);
