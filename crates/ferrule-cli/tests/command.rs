//! Runs the program as a person would, and looks at what it prints.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// A file that `tests/k/record.py` has written, or that it was given.
fn recorded(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/k").join(name)
}

fn ferrule() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ferrule"))
}

fn output(command: &mut Command) -> (String, String, Option<i32>) {
    let Output { status, stdout, stderr } = command.output().unwrap();
    (String::from_utf8(stdout).unwrap(), String::from_utf8(stderr).unwrap(), status.code())
}

/// Runs one of the programs in the IMP language from the start that K has given it.
fn imp(command: &str, program: &str, options: &[&str]) -> (String, String, Option<i32>) {
    let start = recorded(&format!("imp/results/{program}.start.kore"));
    let definition = recorded("imp/definition.kore");
    output(ferrule().arg(command).args([definition, start]).args(options))
}

#[test]
fn it_prints_where_a_program_ends() {
    let (answer, statistics, code) = imp("run", "sum.imp", &["--statistics"]);
    assert_eq!(code, Some(0), "{statistics}");
    assert!(answer.contains(r#"\dv{SortId{}}("sum")"#), "{answer}");
    assert!(statistics.contains(" steps in "), "{statistics}");
    let (ends, errors, code) = imp("search", "sum.imp", &[]);
    assert_eq!((ends, errors.as_str(), code), (answer, "", Some(0)));
}

/// Nothing that K has compiled is needed for this.
#[test]
fn it_runs_a_program_from_its_own_text() {
    let files = [recorded("imp/imp.k"), recorded("imp/programs/sum.imp")];
    let (answer, errors, code) = output(ferrule().arg("run").args(&files));
    let end = "\
<generatedTop>
  <T>
    <k> .K </k>
    <state> n |-> 0 sum |-> 5050 </state>
  </T>
  <generatedCounter> 0 </generatedCounter>
</generatedTop>
";
    assert_eq!((answer.as_str(), errors.as_str(), code), (end, "", Some(0)));
    let (_, errors, code) = output(ferrule().arg("run").args(&files).args(["--main", "NONE"]));
    assert_eq!(code, Some(1));
    assert!(errors.contains("there is no module 'NONE'"), "{errors}");
}

#[test]
fn it_proves_claims() {
    let file = recorded("../proofs/imp-loops.k");
    let (answer, errors, code) = output(ferrule().arg("prove").arg(&file));
    assert_eq!((errors.as_str(), code), ("", Some(0)));
    assert_eq!(answer.lines().filter(|line| line.ends_with(": proved")).count(), 4, "{answer}");
    // Nothing but a proof of every claim ends well.
    for options in [["--seconds", "0"], ["--z3", "/nowhere/z3"]] {
        let (answer, errors, code) = output(ferrule().arg("prove").arg(&file).args(options));
        assert_eq!((answer.as_str(), code), ("", Some(1)));
        assert!(errors.contains("gave up: "), "{errors}");
    }
    let (_, errors, code) = output(ferrule().arg("prove").arg(recorded("imp/imp.k")));
    assert_eq!(code, Some(1));
    assert!(errors.contains("there is no claim to prove"), "{errors}");
}

/// Asks about a function that is written in C's tree.
fn ask(question: &str, function: &str, options: &[&str]) -> (String, String, Option<i32>) {
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{question}.tree"));
    std::fs::write(&program, function).unwrap();
    let tree = recorded("../../definitions/tree.k");
    output(ferrule().arg(question).args([tree, program]).args(options))
}

#[test]
fn it_answers_questions_about_every_input() {
    let said = |answer: &str| (answer.to_owned(), String::new(), Some(0));
    let hidden = "uint32 f(uint32 a, uint32 b) { return (a ^ b) + 2 * (a & b); }";
    assert_eq!(ask("summarize", hidden, &[]), said("always: returned(a0 + a1)\n"));
    let writes = "extern 4096 void g(int32); void f(int32* p) { g(1); *p = 5; }";
    let (answer, _, _) = ask("summarize", writes, &[]);
    assert!(answer.contains("\n  calls 0x1000(1)\n  memory[a0, 4] = 5\n"), "{answer}");
    let junk = "uint32 f(uint32 a) { return a * (a + 1) % 2 == 0; }";
    assert_eq!(ask("always", junk, &[]), said("true for every input\n"));
    let (answer, errors, code) = ask("always", "uint32 f(uint32 a) { return a; }", &[]);
    assert!(answer.starts_with("false for input("), "{answer}{errors}");
    assert_eq!(code, Some(0));
    let (answer, errors, _) = ask("values", "uint32 f(uint32 a) { return a & 2; }", &[]);
    let starts: Vec<&str> = answer.lines().map(|line| &line[..12]).collect();
    assert_eq!(starts, ["0 for input(", "2 for input("], "{answer}{errors}");
    let many = ask("values", "uint32 f(uint32 a) { return a; }", &["--at-most", "3"]);
    assert_eq!((many.0.as_str(), many.2), ("", Some(1)));
    assert!(many.1.starts_with("gave up: "), "{}", many.1);
}

#[test]
fn it_says_why_there_is_no_answer() {
    let (answer, reason, code) = imp("run", "sum.imp", &["--steps", "10"]);
    assert_eq!((answer.as_str(), code), ("", Some(1)));
    assert_eq!(reason, "gave up: the limit on steps was reached\n");
    let missing = output(ferrule().args(["run", "nowhere.kore", "nothing.kore"]));
    assert!(missing.1.starts_with("nowhere.kore: "), "{}", missing.1);
    assert_eq!(missing.2, Some(1));
}

#[test]
fn a_wrong_call_is_explained() {
    let (_, errors, code) = output(ferrule().arg("walk"));
    assert_eq!(code, Some(2));
    assert!(errors.contains("Usage: ferrule"), "{errors}");
    let (help, _, code) = output(ferrule().arg("--help"));
    assert_eq!(code, Some(0));
    assert!(help.contains("Runs programs with the rules of their language"), "{help}");
}

/// As in `ferrule run … | head -c 1`.
#[test]
fn it_does_not_mind_if_nobody_reads_on() {
    let start = recorded("imp/results/sum.imp.start.kore");
    let mut command = ferrule();
    command.arg("run").args([recorded("imp/definition.kore"), start]);
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    drop(child.stdout.take());
    let Output { status, stderr, .. } = child.wait_with_output().unwrap();
    assert_eq!((status.code(), String::from_utf8(stderr).unwrap().as_str()), (Some(0), ""));
}
