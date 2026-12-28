//! Asks questions about programs that are given as text.

use ferrule_engine::Limits;
use ferrule_symbolic::{Asked, Options};
use std::path::Path;
use std::time::Duration;

/// A definition that comes with Ferrule.
pub struct Language(ferrule_language::Language);

impl Language {
    pub fn load(name: &str) -> Language {
        Language::with_rules(name, "")
    }

    /// The definition with more rules in its last module.
    pub fn with_rules(name: &str, rules: &str) -> Language {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../definitions").join(name);
        let mut text = std::fs::read_to_string(&file).unwrap();
        text.insert_str(text.rfind("endmodule").unwrap(), rules);
        let language = ferrule_language::Language::from_k(&file.to_string_lossy(), &text, None);
        Language(language.unwrap_or_else(|error| panic!("{error}")))
    }

    pub fn ask<T>(&self, program: &str, question: impl FnOnce(&mut Asked) -> T) -> T {
        let engine = &self.0.engine;
        let mut store = engine.definition().new_store();
        let program = self.0.parse(&mut store, "program", program, None);
        let program = program.unwrap_or_else(|error| panic!("{error}"));
        let limits = Limits { time: Duration::from_secs(30), ..Limits::default() };
        let options = Options { limits, ..Options::default() };
        question(&mut Asked::new(engine, store, program, options))
    }
}
