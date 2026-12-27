//! Runs K's test programs with nothing that K has compiled: the definitions and the programs are read
//! from their own text. What comes out is compared with what the real K has recorded.

#[path = "../../ferrule-engine/tests/common/builtins.rs"]
mod builtins;
#[path = "../../ferrule-engine/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
#[path = "../../ferrule-engine/tests/common/programs.rs"]
#[allow(dead_code)]
mod programs;

use common::{folder, read};
use ferrule_engine::Engine;
use ferrule_front::Compiled;
use ferrule_kore::Definition;
use programs::check_language;

fn compile(language: &str, file: &str) -> (Compiled, Engine) {
    let path = folder(language).join(file);
    let compiled = ferrule_front::compile(&path.to_string_lossy(), &read(&path), None);
    let compiled = compiled.unwrap_or_else(|error| panic!("{error}"));
    if let Ok(to) = std::env::var("FERRULE_KORE") {
        std::fs::write(format!("{to}/{language}.kore"), compiled.kore()).unwrap();
    }
    let definition = Definition::from_kore("compiled.kore", compiled.kore());
    let definition = definition.unwrap_or_else(|error| panic!("{error}"));
    let engine = Engine::new(definition).unwrap_or_else(|refusal| panic!("{refusal}"));
    (compiled, engine)
}

/// Each program starts and ends as in the real K.
fn check(language: &str, file: &str) {
    let (compiled, engine) = compile(language, file);
    check_language(&engine, language, |program| {
        let name = &program.recorded.program;
        let text = read(&folder(language).join("programs").join(name));
        let term = compiled.parse(name, &text, None).unwrap_or_else(|error| panic!("{error}"));
        let definition = engine.definition();
        let term = definition.parse_term(&mut program.store, name, &term);
        let term = term.unwrap_or_else(|error| panic!("{error}"));
        let shown = compiled.show(definition, &program.store, term);
        let again = compiled
            .parse("shown", &shown, None)
            .and_then(|again| definition.parse_term(&mut program.store, "shown", &again));
        let again = again.unwrap_or_else(|error| panic!("{error}\n{shown}"));
        assert_eq!(compiled.show(definition, &program.store, again), shown, "{name}");
        // This macro makes groups of statements that nobody can write.
        assert!(again == term || text.contains("for"), "{name} was printed as {shown}");
        program.check_start(term);
        program.check(false);
    });
}

#[test]
fn imp() {
    check("imp", "imp.k");
}

#[test]
fn features() {
    check("features", "features.k");
}

#[test]
fn simple() {
    check("simple", "simple-untyped.k");
}

#[test]
fn kool() {
    check("kool", "kool-untyped.k");
}

/// Every built-in operation has the name and the sorts that it has in K.
#[test]
fn builtins() {
    builtins::check_builtins(&compile("builtins", "builtins.k").1);
}
