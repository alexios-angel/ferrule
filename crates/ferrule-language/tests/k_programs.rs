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
use ferrule_language::Language;
use programs::check_language;

fn load(language: &str, file: &str) -> Language {
    let language = Language::load(&folder(language).join(file), None);
    language.unwrap_or_else(|error| panic!("{error}"))
}

/// Each program starts and ends as in the real K.
fn check(name: &str, file: &str) {
    let language = load(name, file);
    check_language(&language.engine, name, |program| {
        let text = read(&folder(name).join("programs").join(&program.recorded.program));
        let name = &program.recorded.program;
        let term = language.parse(&mut program.store, name, &text, None);
        let term = term.unwrap_or_else(|error| panic!("{error}"));
        let shown = language.show(&program.store, term);
        let again = language.parse(&mut program.store, "shown", &shown, None);
        let again = again.unwrap_or_else(|error| panic!("{error}\n{shown}"));
        assert_eq!(language.show(&program.store, again), shown, "{name}");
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
    builtins::check_builtins(&load("builtins", "builtins.k").engine);
}
