//! Questions to the real Z3. `FERRULE_Z3` names the program if it isn't in the `PATH`.

use ferrule_smt::{Answer, Query, Reason, Solver};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const STEPS: u64 = 10_000_000;
const TIME: Duration = Duration::from_secs(20);

fn solver() -> Solver {
    let program = std::env::var_os("FERRULE_Z3").map_or_else(|| "z3".into(), PathBuf::from);
    Solver::new(&program, 512)
}

fn query(text: &str, wanted: &[&str]) -> Query {
    Query { text: text.to_owned(), wanted: wanted.iter().map(|&name| name.to_owned()).collect() }
}

#[test]
fn one_process_answers_many_questions() {
    let mut solver = solver();
    let x = "(declare-const x (_ BitVec 8))";
    let sum = query(&format!("{x}(assert (= (bvadd x #x01) #x00))"), &["x"]);
    let never = query(&format!("{x}(assert (bvult x #x00))"), &["x"]);
    for _ in 0..3 {
        assert_eq!(
            solver.ask(&sum, STEPS, TIME, &mut || false).unwrap(),
            Answer::Sometimes(vec![255u32.into()])
        );
        assert_eq!(solver.ask(&never, STEPS, TIME, &mut || false).unwrap(), Answer::Never);
    }
}

/// Too hard for a few steps or a moment: two large numbers whose product is given.
fn hard() -> Query {
    let text = "(declare-const p (_ BitVec 64))(declare-const q (_ BitVec 64))
        (assert (= (bvmul p q) #x6f29d5c1a4be9d8b))
        (assert (bvult p #x00000000ffffffff))(assert (bvult q #x00000000ffffffff))
        (assert (bvult #x0000000000000001 p))(assert (bvult #x0000000000000001 q))";
    query(text, &["p"])
}

#[test]
fn a_limit_is_never_an_answer() {
    let mut solver = solver();
    assert_eq!(
        solver.ask(&hard(), 1000, TIME, &mut || false).unwrap(),
        Answer::Unknown(Reason::Steps)
    );
    let start = Instant::now();
    let moment = Duration::from_millis(100);
    assert_eq!(
        solver.ask(&hard(), u64::MAX >> 32, moment, &mut || false).unwrap(),
        Answer::Unknown(Reason::Time)
    );
    assert!(start.elapsed() < Duration::from_secs(5));
    // Nor is an interruption, which comes at some moment while Z3 works.
    let asked = solver.ask(&hard(), u64::MAX >> 32, TIME, &mut || true).unwrap();
    assert_eq!(asked, Answer::Unknown(Reason::Time));
    assert!(start.elapsed() < Duration::from_secs(5));
    // After that it is ready for the next question.
    assert_eq!(
        solver.ask(&query("(assert false)", &[]), STEPS, TIME, &mut || false).unwrap(),
        Answer::Never
    );
}

#[test]
fn a_mistake_is_never_an_answer() {
    let mut solver = solver();
    // Z3 goes on after an error, and would then say "sat" about what is left.
    let answer = solver.ask(&query("(assert (= x y))", &[]), STEPS, TIME, &mut || false).unwrap();
    assert!(matches!(answer, Answer::Unknown(Reason::Other(_))), "{answer:?}");
    assert!(Solver::new(Path::new("/not/there"), 1).ask(&hard(), 1, TIME, &mut || false).is_err());
}
