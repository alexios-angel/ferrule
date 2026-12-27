//! Asks questions about programs that are given as text.

use ferrule_engine::{Engine, Limits};
use ferrule_front::Compiled;
use ferrule_kore::Definition;
use ferrule_symbolic::{Asked, Options};
use ferrule_term::Store;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A definition that comes with Ferrule.
pub struct Language {
    syntax: Mutex<Compiled>,
    engine: Engine,
}

impl Language {
    pub fn load(name: &str) -> Language {
        Language::with_rules(name, "")
    }

    /// The definition with more rules in its last module.
    pub fn with_rules(name: &str, rules: &str) -> Language {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../definitions").join(name);
        let mut text = std::fs::read_to_string(&file).unwrap();
        text.insert_str(text.rfind("endmodule").unwrap(), rules);
        let syntax = ferrule_front::compile(&file.to_string_lossy(), &text, None);
        let syntax = syntax.unwrap_or_else(|error| panic!("{error}"));
        let definition = Definition::from_kore("compiled.kore", syntax.kore()).unwrap();
        let engine = Engine::new(definition).unwrap_or_else(|refusal| panic!("{refusal}"));
        Language { syntax: Mutex::new(syntax), engine }
    }

    pub fn ask<T>(&self, program: &str, question: impl FnOnce(&mut Asked) -> T) -> T {
        let program = self.syntax.lock().unwrap().parse("program", program, None);
        let program = program.unwrap_or_else(|error| panic!("{error}"));
        let definition = self.engine.definition();
        let mut store = Store::above(Arc::clone(&definition.store));
        let program = definition.parse_term(&mut store, "program", &program).unwrap();
        let solver = std::env::var_os("FERRULE_Z3").map_or_else(|| "z3".into(), PathBuf::from);
        let limits = Limits { time: Duration::from_secs(30), ..Limits::default() };
        let (engine, trusted) = (&self.engine, Vec::new());
        let options = Options { solver: &solver, limits, save_queries: None };
        question(&mut Asked { engine, store, program, options, trusted })
    }
}
