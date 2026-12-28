//! A long run goes through most of its rounds without looking at the rules again. These tests compare
//! that with plain rewriting, for random programs that are stopped at random places.

#[path = "../../ferrule-engine/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;

use common::{LIMITS, folder, read, store};
use ferrule_builtins::{Call, Outcome, Problem};
use ferrule_engine::{Engine, Input, Limit, Limits, Partial, Pause, Run, Stop, Unknowns};
use ferrule_front::Compiled;
use ferrule_kore::Definition;
use ferrule_term::{Store, TermId};
use proptest::prelude::*;
use std::fmt::Write;
use std::path::Path;

/// Nothing is unknown here. A run that is ready for unknown values does every step by itself.
struct Nothing;

impl Unknowns for Nothing {
    fn apply(&mut self, _: &'static str, _: &mut Call) -> Outcome {
        Err(Problem::Unknown)
    }

    fn decide(&mut self, _: &Store, _: TermId) -> Option<bool> {
        None
    }
}

struct Language {
    compiled: Compiled,
    engine: Engine,
}

impl Language {
    fn new(path: &Path) -> Language {
        let compiled = ferrule_front::compile(&path.to_string_lossy(), &read(path), None).unwrap();
        let definition = Definition::from_kore("compiled.kore", compiled.kore()).unwrap();
        let engine = Engine::new(definition).unwrap_or_else(|refusal| panic!("{refusal}"));
        Language { compiled, engine }
    }

    /// The first configuration of a program.
    fn start(&self, store: &mut Store, program: &str) -> TermId {
        let term = self.compiled.parse("program", program, None);
        let term = term.unwrap_or_else(|error| panic!("{error}\n{program}"));
        let term = self.engine.definition().parse_term(store, "program", &term).unwrap();
        let start = self.engine.start(store, term, Input::Text("")).unwrap();
        self.engine.evaluate(store, start, LIMITS, &mut || false).unwrap()
    }

    fn run(&self, store: &mut Store, start: TermId, depth: u64, steps: u64) -> Result<Run, Stop> {
        self.engine.run(store, start, depth, Limits { steps, ..LIMITS }, &mut || false)
    }

    /// Runs a program up to some depth in both ways.
    fn check(&self, program: &str, depth: u64) {
        let store = &mut store(&self.engine);
        let start = self.start(store, program);
        let plain = self.engine.explore(store, start, depth, LIMITS, &mut || false, &mut Nothing);
        match plain {
            // Some numbers get too long.
            Err(stop) => {
                let same = self.run(store, start, depth, LIMITS.steps).unwrap_err();
                assert_eq!(same, stop, "{program}");
            }
            // Something can't be computed, and that is no end either.
            Ok(Partial { pause: Pause::Depends(_), .. }) => {
                self.run(store, start, depth, LIMITS.steps).unwrap_err();
            }
            Ok(plain) => self.compare(store, start, depth, &plain),
        }
    }

    /// Compares a run that has come to its end, or to this depth.
    fn compare(&self, store: &mut Store, start: TermId, depth: u64, plain: &Partial) {
        // The last step may have looked at more rules than those that it has applied.
        let run = self.run(store, start, depth, plain.applied + 1).unwrap();
        let shown = |term| self.engine.definition().print(store, term).to_string();
        assert!(run.term == plain.term, "{}\n{}", shown(run.term), shown(plain.term));
        assert_eq!((run.steps, run.finished), (plain.steps, plain.pause == Pause::Finished));
        if plain.steps == depth {
            let stop = self.run(store, start, depth, plain.applied - 1).unwrap_err();
            assert_eq!(stop, Stop::Limit(Limit::Steps), "after {} rules", plain.applied);
        }
    }
}

/// Writes a program that depends on a number only.
struct Writer {
    seed: u64,
    text: String,
    /// The variables that can be used, and those that count rounds.
    variables: Vec<String>,
    counters: usize,
    /// Which function is written. A function calls only those before it, or itself.
    function: usize,
}

impl Writer {
    /// A random number below `end`.
    fn pick(&mut self, end: u64) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 11) % end
    }

    fn variable(&mut self) -> String {
        let at = self.pick(self.variables.len() as u64);
        self.variables[usize::try_from(at).unwrap()].clone()
    }

    fn number(&mut self) -> String {
        let numbers =
            ["0", "1", "2", "3", "7", "100", "4611686018427387904", "9223372036854775807"];
        numbers[usize::try_from(self.pick(numbers.len() as u64)).unwrap()].to_owned()
    }

    fn expression(&mut self, depth: u32) -> String {
        match self.pick(if depth == 0 { 4 } else { 11 }) {
            0 => self.number(),
            1..=3 => self.variable(),
            4 => format!("x[{} % 8]", self.variable()),
            5 if self.function > 0 => {
                let function = self.pick(self.function as u64);
                format!("f{function}({}, x)", self.expression(depth - 1))
            }
            kind => {
                let operation = ["+", "-", "*", "/", "%", "+"][usize::try_from(kind - 5).unwrap()];
                let (a, b) = (self.expression(depth - 1), self.expression(depth - 1));
                format!("({a} {operation} {b})")
            }
        }
    }

    fn condition(&mut self) -> String {
        let operation = ["<", "<=", ">", ">=", "==", "!="][usize::try_from(self.pick(6)).unwrap()];
        let (a, b) = (self.expression(1), self.expression(1));
        match self.pick(5) {
            0 => format!("{a} {operation} {b} && {b} != 3"),
            1 => format!("!({a} {operation} {b})"),
            _ => format!("{a} {operation} {b}"),
        }
    }

    fn block(&mut self, depth: u32, inside: &str) {
        let known = self.variables.len();
        self.text.push_str("{\n");
        for _ in 0..=self.pick(3) {
            self.statement(depth);
        }
        self.text.push_str(inside);
        self.text.push_str("}\n");
        self.variables.truncate(known);
    }

    fn statement(&mut self, depth: u32) {
        let kind = self.pick(if depth == 0 { 9 } else { 14 });
        match kind {
            0..=4 => {
                let (variable, value) = (self.variable(), self.expression(2));
                // Without this, the numbers would soon fill the memory.
                let modulus = ["", " % 1009", " % 18446744073709551557"];
                let modulus = modulus[usize::try_from(self.pick(8).min(2)).unwrap()];
                writeln!(self.text, "{variable} = ({value}){modulus};").unwrap();
            }
            5 | 6 => {
                let (place, value) = (self.variable(), self.expression(1));
                writeln!(self.text, "x[{place} % 8] = {value} % 1000003;").unwrap();
            }
            7 => {
                let value = self.expression(1);
                let name = format!("v{}", self.variables.len());
                writeln!(self.text, "var {name} = {value} % 65537;").unwrap();
                self.variables.push(name);
            }
            8 => match self.pick(6) {
                0 => {
                    let value = self.expression(1);
                    writeln!(self.text, "print({value}, \"!\");").unwrap();
                }
                1 | 2 => self.change_text(),
                _ => {}
            },
            9 | 10 => {
                let condition = self.condition();
                write!(self.text, "if ({condition}) ").unwrap();
                self.block(depth - 1, "");
                self.text.push_str("else ");
                self.block(depth - 1, "");
            }
            11 | 12 => self.repeat(depth),
            _ => {
                self.text.push_str("try ");
                let condition = self.condition();
                let value = self.expression(0);
                self.block(depth - 1, &format!("if ({condition}) {{ throw {value}; }}\n"));
                self.text.push_str("catch(e) ");
                self.variables.push("e".to_owned());
                self.block(depth - 1, "");
                self.variables.pop();
            }
        }
    }

    /// Makes the text in `t` longer until it has a certain length, and starts again then.
    fn change_text(&mut self) {
        let variable = self.variable();
        let shorter = format!("{{ {variable} = {variable} + 1; t = \"\"; }}");
        let longer = "{ t = t + \"ab\"; }";
        writeln!(self.text, "if (t == \"ababab\") {shorter} else {longer}").unwrap();
    }

    fn repeat(&mut self, depth: u32) {
        let counter = format!("i{}", self.counters);
        self.counters += 1;
        let most = [3, 10, 60][usize::try_from(self.pick(3)).unwrap()];
        writeln!(self.text, "var {counter} = 0;\nwhile ({counter} < {most}) ").unwrap();
        self.variables.push(counter.clone());
        // Nobody else may change it, or the loop would never end. So a copy is what others see.
        let copy = self.variables.len() - 1;
        self.variables[copy] = "c".to_owned();
        self.block(depth - 1, &format!("{counter} = {counter} + 1; c = {counter};\n"));
        self.variables.remove(copy);
    }
}

/// A program with some functions, whose main one repeats its statements often.
fn program(seed: u64, function_word: &'static str) -> String {
    let variables = Vec::new();
    let mut writer =
        Writer { seed: seed | 1, text: String::new(), variables, counters: 0, function: 0 };
    let functions = writer.pick(3);
    for function in 0..functions {
        writeln!(writer.text, "{function_word} f{function}(a, x) {{\nvar b = 1, c = 2, t = \"\";")
            .unwrap();
        writer.variables = ["a", "b", "c"].map(str::to_owned).to_vec();
        if writer.pick(2) == 0 {
            writeln!(writer.text, "a = a % 6; if (a > 1) {{ b = f{function}(a - 1, x); }}")
                .unwrap();
        }
        writer.statement(1);
        writer.statement(0);
        let value = writer.expression(1);
        writeln!(writer.text, "return {value} % 1000003;\n}}").unwrap();
        writer.function += 1;
    }
    let main = if function_word == "method" { "Main" } else { "main" };
    writeln!(writer.text, "{function_word} {main}() {{").unwrap();
    // Nobody checks how long the array is. So x[5] is another name for a, x[6] for b, and x[7] for c.
    writer.text.push_str("var x[5], a = 1, b = 2, c = 3, t = \"\";\n");
    writer.text.push_str("for (var i = 0; i < 5; ++i) { x[i] = i * i; }\n");
    writer.variables = ["a", "b", "c"].map(str::to_owned).to_vec();
    writer.text.push_str("var n = 0;\nwhile (n < 400) ");
    writer.block(2, "n = n + 1;\n");
    writer.text.push_str("print(a, b, c, x[0], x[4], t);\n}\n");
    writer.text
}

/// The same for IMP, which has nothing but integers and loops.
struct Imp {
    writer: Writer,
    /// How many variables count rounds.
    counters: usize,
}

impl Imp {
    fn number(&mut self) -> String {
        let numbers =
            ["a", "b", "c", "a", "b", "c", "0", "1", "-1", "2", "7", "9223372036854775807"];
        numbers[usize::try_from(self.writer.pick(numbers.len() as u64)).unwrap()].to_owned()
    }

    fn expression(&mut self) -> String {
        let (a, b, c) = (self.number(), self.number(), self.number());
        match self.writer.pick(5) {
            0 => a,
            1 => format!("{a} + {b}"),
            2 => format!("{a} / {b}"),
            3 => format!("({a} + {b}) / {c}"),
            _ => format!("{a} + {b} / 3"),
        }
    }

    fn condition(&mut self) -> String {
        let (a, b, c) = (self.number(), self.expression(), self.number());
        match self.writer.pick(3) {
            0 => format!("{a} <= {b}"),
            1 => format!("!({a} <= {b})"),
            _ => format!("{a} <= {b} && !({c} <= {a})"),
        }
    }

    fn block(&mut self, depth: u32) -> String {
        let count = self.writer.pick(3) + 1;
        (0..count).map(|_| self.statement(depth)).collect()
    }

    fn statement(&mut self, depth: u32) -> String {
        match self.writer.pick(if depth == 0 { 3 } else { 6 }) {
            0..=2 => {
                let to = ["a", "b", "c"][usize::try_from(self.writer.pick(3)).unwrap()];
                format!("{to} = {};\n", self.expression())
            }
            3 | 4 => {
                let (condition, yes) = (self.condition(), self.block(depth - 1));
                format!("if ({condition}) {{\n{yes}}} else {{\n{}}}\n", self.block(depth - 1))
            }
            _ => {
                let most = [2, 9, 50][usize::try_from(self.writer.pick(3)).unwrap()];
                self.repeat(depth, most)
            }
        }
    }

    fn repeat(&mut self, depth: u32, most: u32) -> String {
        let counter = format!("i{}", self.counters);
        self.counters += 1;
        let block = self.block(depth - 1);
        let next = format!("{counter} = {counter} + 1;");
        format!("{counter} = 0;\nwhile (!({most} <= {counter})) {{\n{block}{next}\n}}\n")
    }

    fn program(seed: u64) -> String {
        let (text, variables) = (String::new(), Vec::new());
        let seed = seed | 1;
        let writer = Writer { seed, text, variables, counters: 0, function: 0 };
        let mut own = Imp { writer, counters: 0 };
        let text = own.repeat(3, 3000);
        let counters: String = (0..own.counters).map(|counter| format!(", i{counter}")).collect();
        format!("int a, b, c{counters};\na = 1; b = 2; c = 3;\n{text}")
    }
}

/// Checks a language with random programs. `PROPTEST_CASES` can ask for more of them.
fn check(definition: &Path, program: impl Fn(u64) -> String) {
    let language = Language::new(definition);
    let cases = std::env::var("PROPTEST_CASES").ok().and_then(|cases| cases.parse().ok());
    proptest!(ProptestConfig::with_cases(cases.unwrap_or(64)), |(seed: u64, depth in 1000u64..60_000)| {
        language.check(&program(seed), depth);
    });
}

/// Runs a SIMPLE program to its end, and checks that it prints this number.
fn check_output(program: &str, wanted: i64) {
    let simple = Language::new(&folder("simple").join("simple-untyped.k"));
    let store = &mut store(&simple.engine);
    let start = simple.start(store, program);
    let run = simple.run(store, start, u64::MAX, u64::MAX).unwrap();
    let end = simple.engine.definition().print(store, run.term).to_string();
    let output = end.split("Lbl'-LT-'output'-GT-'").nth(1).unwrap();
    assert!(run.finished && output.contains(&format!("(\"{wanted}\")")), "{wanted}: {output}");
}

/// Such a run fills the memory many times. What was thrown away must not be used again.
#[test]
fn a_long_run_cleans_up_behind_itself() {
    let program = "function next(a, n, k) { var b = a * k + n; return b % 1009; }
        function main() {
            var s = 1, t = 0, k = 3;
            for (var i = 0; i < 6000; ++i) {
                k = k * 1;
                s = next(s, i, k);
                if (s % 7 == 0) { t = t - 1; } else { t = t + s; }
            }
            print(t);
        }";
    let (_, wanted) = (0..6000).fold((1, 0), |(s, t), i| {
        let s = (s * 3 + i) % 1009;
        (s, if s % 7 == 0 { t - 1 } else { t + s })
    });
    check_output(program, wanted);
}

/// The array has one item, so `x[1]` is the variable that comes after it.
#[test]
fn a_variable_can_have_a_second_name() {
    let program = "function main() {
            var x[1], a = 1, t = 0, i = 0;
            while (i < 3000) { t = t + a; x[1] = i; i = i + 1; }
            print(t);
        }";
    check_output(program, 1 + (0..2999).sum::<i64>());
}

#[test]
fn random_programs_do_the_same() {
    check(&folder("simple").join("simple-untyped.k"), |seed| program(seed, "function"));
}

#[test]
fn random_programs_with_objects_do_the_same() {
    check(&folder("kool").join("kool-untyped.k"), |seed| {
        format!("class Main {{\n{}}}\n", program(seed, "method"))
    });
}

#[test]
fn random_programs_with_integers_do_the_same() {
    check(&folder("imp").join("imp.k"), Imp::program);
}

#[test]
fn random_changes_of_a_list_do_the_same() {
    let queue = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/queue.k");
    check(&queue, |seed| format!("30000 rounds from {}", seed % 2_147_483_647));
}
