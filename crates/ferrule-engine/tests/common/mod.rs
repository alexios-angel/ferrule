//! What the tests share: the files that `tests/k/record.py` wrote, and the definitions in them.

use ferrule_engine::{Engine, Limits};
use ferrule_kore::Definition;
use ferrule_term::Store;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Enough for everything here, and too little for a mistake to bring the machine down.
pub const LIMITS: Limits =
    Limits { steps: u64::MAX, time: Duration::from_secs(60), memory: 256 << 20 };

pub fn folder(language: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/k").join(language)
}

pub fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Compiles the definition that K wrote as KORE.
pub fn engine(language: &str) -> Engine {
    let path = folder(language).join("definition.kore");
    let definition = Definition::from_kore(&path.to_string_lossy(), &read(&path));
    let definition = definition.unwrap_or_else(|error| panic!("{error}"));
    Engine::new(definition).unwrap_or_else(|refusal| panic!("{refusal}"))
}

pub fn store(engine: &Engine) -> Store {
    Store::above(Arc::clone(&engine.definition().store))
}
