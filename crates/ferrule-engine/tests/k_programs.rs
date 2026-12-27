//! Runs K's test programs with the definitions that K has compiled.

mod common;
#[path = "common/programs.rs"]
mod programs;

use common::engine;
use programs::check_language;

#[test]
fn imp() {
    check_language(&engine("imp"), "imp", |program| program.check(true));
}

#[test]
fn features() {
    check_language(&engine("features"), "features", |program| program.check(true));
}

#[test]
fn simple() {
    check_language(&engine("simple"), "simple", |program| program.check(true));
}

#[test]
fn kool() {
    check_language(&engine("kool"), "kool", |program| program.check(true));
}

#[test]
fn initializers() {
    for language in ["imp", "features", "simple", "kool"] {
        check_language(&engine(language), language, |program| program.check_initializer());
    }
}
