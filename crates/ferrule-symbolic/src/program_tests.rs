//! Random programs with an unknown input. For every concrete input, exactly one of the ways that
//! were found applies, and it gives what the program gives when it runs on that input.

use crate::ask::Options;
use crate::explore::Side;
use crate::input::Input;
use crate::memory::Memory;
use crate::question::Question;
use crate::rules::Rules;
use crate::run::End;
use crate::state::State;
use crate::value::Values;
use ferrule_engine::{Engine, Limits};
use ferrule_front::Compiled;
use ferrule_kore::Definition;
use ferrule_term::{Store, TermId};
use num_bigint::BigUint;
use proptest::prelude::*;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

struct Language {
    syntax: Compiled,
    engine: Engine,
}

impl Language {
    fn program(&self, text: &str) -> (Side<'_>, TermId) {
        let kore = self.syntax.parse("program", text, None);
        let kore = kore.unwrap_or_else(|error| panic!("{error}\n{text}"));
        let definition = self.engine.definition();
        let mut store = Store::above(Arc::clone(&definition.store));
        let program = definition.parse_term(&mut store, "program", &kore).unwrap();
        (Side { engine: &self.engine, store }, program)
    }
}

fn load(name: &str) -> Language {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../definitions").join(name);
    let text = std::fs::read_to_string(&file).unwrap();
    let syntax = ferrule_front::compile(&file.to_string_lossy(), &text, None);
    let syntax = syntax.unwrap_or_else(|error| panic!("{error}"));
    let definition = Definition::from_kore("compiled.kore", syntax.kore()).unwrap();
    let engine = Engine::new(definition).unwrap_or_else(|refusal| panic!("{refusal}"));
    Language { syntax, engine }
}

/// Bytes by their address, first those of the registers and then those of the memory.
type Bytes = [BTreeMap<BigUint, BigUint>; 2];

/// How a run ends: in which way, with which value, and with which bytes.
struct Outcome {
    end: String,
    written: Bytes,
}

fn outcome(question: &mut Question, side: &Side, term: TermId, input: &mut Input) -> Outcome {
    let end = match question.end(side, term) {
        End::Returned(Some(value)) => {
            format!("returned {}", question.context.values.evaluate(value, input))
        }
        End::Returned(None) => "returned".to_owned(),
        End::Undefined(why) => format!("undefined {why}"),
        End::Open(why) => format!("open {why}"),
        End::Refused(why) => format!("refused {why}"),
    };
    let written = ["<registers>", "<memory>"].map(|cell| {
        // The tree has no registers.
        let Some(cell) = side.cell(term, cell) else { return BTreeMap::new() };
        let memory = question.context.memory_of(&side.store, side.engine.names(), cell).unwrap();
        bytes(&mut question.context.values, &memory, input)
    });
    Outcome { end, written }
}

/// The bytes that were written.
fn bytes(values: &mut Values, memory: &Memory, input: &mut Input) -> BTreeMap<BigUint, BigUint> {
    let mut bytes = BTreeMap::new();
    for chunk in &memory.chunks {
        for at in 0..chunk.place.size {
            let address = chunk.place.address(values, at);
            let low = if chunk.big { chunk.place.size - 1 - at } else { at };
            let byte = values.part(chunk.value, 8 * low, 8);
            let (address, byte) = (values.evaluate(address, input), values.evaluate(byte, input));
            assert!(bytes.insert(address, byte).is_none(), "two chunks overlap");
        }
    }
    bytes
}

fn check(language: &Language, program: &str, inputs: Vec<Input>) -> Result<(), TestCaseError> {
    let (mut side, program) = language.program(program);
    let options =
        Options { solver: Path::new("z3"), limits: Limits::default(), save_queries: None };
    let mut interrupted = || false;
    let mut question = Question::new(&options, Rules::default(), &mut interrupted);
    let start = question.begin(&mut side, program).unwrap();
    let states = question.explore(&mut side, vec![start]);
    let states = states.map_err(|why| TestCaseError::reject(why.reason))?;
    for input in inputs {
        check_input(&mut question, &mut side, program, &states, input)?;
    }
    Ok(())
}

fn check_input(
    question: &mut Question,
    side: &mut Side,
    program: TermId,
    states: &[State],
    mut input: Input,
) -> Result<(), TestCaseError> {
    question.inputs.push(input.clone());
    let index = question.inputs.len() - 1;
    let term = question.input_term(side, index, 0).unwrap();
    let end = question.run(side, program, term).unwrap();
    let wanted = outcome(question, side, end, &mut input);
    let values = &mut question.context.values;
    let applies = |state: &&State| state.path.iter().all(|&one| values.holds(one, &mut input));
    let found: Vec<&State> = states.iter().filter(applies).collect();
    prop_assert_eq!(found.len(), 1, "this many ways apply to {:?}", input);
    let found = outcome(question, side, found[0].term, &mut input);
    prop_assert_eq!(&found.end, &wanted.end, "{:?}", input);
    for ((found, wanted), name) in
        found.written.iter().zip(&wanted.written).zip(["registers", "memory"])
    {
        for address in found.keys().chain(wanted.keys()) {
            // What only one of them has written must still be as it was. The concrete run starts with
            // the bytes that aren't 0 as if they had been written.
            let before = BigUint::from(input.byte(name, address));
            let [found, wanted] =
                [found, wanted].map(|bytes| bytes.get(address).unwrap_or(&before));
            prop_assert_eq!(found, wanted, "{} {} for {:?}", name, address, input);
        }
    }
    Ok(())
}

fn number() -> impl Strategy<Value = String> {
    prop_oneof![0..5u32, Just(7), Just(8), Just(127), Just(255)].prop_map(|n| n.to_string())
}

/// An expression without side effects. All variables are bytes, so C works on them as `int32`.
fn expression() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        3 => prop::sample::select(vec!["a", "b", "x"]).prop_map(str::to_owned),
        1 => number(),
        1 => prop::sample::select(vec!["*p", "*q", "p[1]"]).prop_map(str::to_owned),
    ];
    leaf.prop_recursive(3, 12, 3, |inner| {
        let operators = vec![
            "+", "-", "*", "&", "|", "^", "/", "%", "<<", ">>", "<", "<=", "==", "!=", "&&", "||",
        ];
        prop_oneof![
            6 => (inner.clone(), prop::sample::select(operators), inner.clone())
                .prop_map(|(a, op, b)| format!("({a} {op} {b})")),
            1 => (inner.clone(), inner.clone(), inner.clone())
                .prop_map(|(a, b, c)| format!("({a} ? {b} : {c})")),
            1 => (prop::sample::select(vec!["-", "~", "!", "(uint8)", "(int8)", "(uint32)"]), inner)
                .prop_map(|(op, a)| format!("({op}{a})")),
        ]
    })
}

fn statement() -> impl Strategy<Value = String> {
    let target = prop::sample::select(vec!["x", "a", "*p", "*q", "p[1]"]);
    let leaf = prop_oneof![
        5 => (target, expression()).prop_map(|(to, from)| format!("{to} = {from};")),
        1 => expression().prop_map(|value| format!("return {value};")),
    ];
    leaf.prop_recursive(2, 8, 3, |inner| {
        prop_oneof![
            (expression(), inner.clone(), inner.clone())
                .prop_map(|(c, a, b)| format!("if ({c}) {{ {a} }} else {{ {b} }}")),
            (expression(), inner.clone()).prop_map(|(c, a)| format!("if ({c}) {{ {a} }}")),
            (inner.clone(), inner).prop_map(|(a, b)| format!("{a} {b}")),
        ]
    })
}

fn program() -> impl Strategy<Value = String> {
    let types = prop::sample::select(vec!["uint8", "int8", "uint16", "int32"]);
    let types = (types.clone(), types);
    (types, prop::collection::vec(statement(), 1..4), expression()).prop_map(
        |((of_p, of_q), body, result)| {
            let body = body.join(" ");
            format!(
                "int32 f(uint8 a, int8 b, {of_p}* p, {of_q}* q) \
                 {{ uint8 x = 0; {body} return {result}; }}"
            )
        },
    )
}

/// Two pointers that are near each other more often than not.
fn input() -> impl Strategy<Value = Input> {
    (any::<u8>(), any::<u8>(), -5..6i64, any::<bool>(), any::<u64>()).prop_map(
        |(a, b, distance, is_near, seed)| {
            let mut input = Input::from_seed(seed);
            let p = 0x1000u64;
            let q = if is_near { p.wrapping_add_signed(distance) } else { seed };
            let given = [("a0", a.into()), ("a1", b.into()), ("a2", p), ("a3", q)];
            input.values.extend(given.map(|(name, value)| (name.into(), value.into())));
            input
        },
    )
}

/// One operation of p-code, on registers that overlap and on memory at unknown addresses.
fn operation() -> impl Strategy<Value = String> {
    let place = |size: u32| {
        let register =
            (0..16 / size).prop_map(move |at| format!("register({}, {size})", at * size));
        // Not every register starts at a multiple of its size.
        let odd = (0..=16 - size).prop_map(move |at| format!("register({at}, {size})"));
        prop_oneof![4 => register, 1 => odd]
    };
    let value = move |size: u32| {
        let number = (0..256u32).prop_map(move |number| format!("const({number}, {size})"));
        prop_oneof![4 => place(size), 1 => number]
    };
    let sizes = || prop::sample::select(vec![1, 2, 4]);
    let alike = prop::sample::select(vec![
        "ADD", "SUB", "MULT", "AND", "OR", "XOR", "LEFT", "RIGHT", "SRIGHT", "DIV", "SREM",
    ]);
    let tests = prop::sample::select(vec!["EQUAL", "LESS", "SLESSEQUAL", "CARRY", "SBORROW"]);
    let pointer = || prop::sample::select(vec!["register(0, 8)", "register(8, 8)"]);
    prop_oneof![
        4 => sizes().prop_flat_map(move |size| (alike.clone(), place(size), value(size), value(size)))
            .prop_map(|(op, to, a, b)| format!("INT_{op}({to}, {a}, {b})")),
        2 => sizes().prop_flat_map(move |size| (tests.clone(), place(1), value(size), value(size)))
            .prop_map(|(op, to, a, b)| format!("INT_{op}({to}, {a}, {b})")),
        1 => (place(4), value(2), any::<bool>()).prop_map(|(to, from, sign)| {
            format!("INT_{}EXT({to}, {from})", if sign { "S" } else { "Z" })
        }),
        1 => (place(2), place(4), 0..3u32)
            .prop_map(|(to, from, at)| format!("SUBPIECE({to}, {from}, const({at}, 4))")),
        2 => sizes().prop_flat_map(move |size| (place(size), pointer()))
            .prop_map(|(to, at)| format!("LOAD({to}, \"ram\", {at})")),
        2 => sizes().prop_flat_map(move |size| (value(size), pointer()))
            .prop_map(|(from, at)| format!("STORE(\"ram\", {at}, {from})")),
        1 => (1..6u32, place(1)).prop_map(|(to, on)| format!("CBRANCH(ram({}, 8), {on})", 4 * to)),
    ]
}

/// Where an operation jumps to.
fn target(op: &str) -> Option<usize> {
    let rest = op.strip_prefix("CBRANCH(ram(")?;
    rest.split(',').next()?.parse().ok()
}

/// Up to five instructions. A jump can only go forward, so that there is no loop.
fn block() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::collection::vec(operation(), 1..4), 1..6).prop_map(|code| {
        let mut text = String::new();
        for (at, operations) in code.iter().enumerate() {
            let items = operations.iter().filter(|op| target(op).is_none_or(|to| to > 4 * at));
            let items: Vec<String> = items.map(|op| format!("ListItem({op})")).collect();
            let items = if items.is_empty() { ".List".to_owned() } else { items.join(" ") };
            text += &format!(" {} |-> instruction({items}, {})", 4 * at, 4 * at + 4);
        }
        format!("block(0,{text})")
    })
}

/// The first two registers are pointers that are near each other more often than not.
fn registers() -> impl Strategy<Value = Input> {
    (-5..6i64, any::<bool>(), any::<u64>()).prop_map(|(distance, is_near, seed)| {
        let mut input = Input::from_seed(seed);
        let first = 0x0102_0304_0506_0708u64;
        let second = if is_near { first.wrapping_add_signed(distance) } else { seed };
        let bytes = first.to_le_bytes().into_iter().chain(second.to_le_bytes());
        let bytes = (0..16u32).map(BigUint::from).zip(bytes);
        input.bytes.entry("registers".into()).or_default().extend(bytes);
        input
    })
}

/// Runs programs of one language. Loading its definition takes longer than a hundred of them.
fn compare(
    file: &str,
    program: impl Strategy<Value = String>,
    input: impl Strategy<Value = Input>,
) {
    let language = load(file);
    // `PROPTEST_CASES` can ask for more.
    let cases = std::env::var("PROPTEST_CASES").ok().and_then(|cases| cases.parse().ok());
    let cases = cases.unwrap_or(100);
    let max_global_rejects = cases / 20 + 5;
    let config = ProptestConfig { cases, max_global_rejects, ..ProptestConfig::default() };
    let mut runner = proptest::test_runner::TestRunner::new(config);
    let given = (program, prop::collection::vec(input, 8));
    let result = runner.run(&given, |(program, inputs)| check(&language, &program, inputs));
    result.unwrap_or_else(|error| panic!("{error}"));
}

#[test]
fn trees_with_unknown_inputs_agree_with_concrete_ones() {
    compare("tree.k", program(), input());
}

#[test]
fn pcode_with_unknown_inputs_agrees_with_concrete_ones() {
    compare("pcode.k", block(), registers());
}

/// Whatever Z3 has said, an answer is only given if the program really does that.
#[test]
fn an_input_that_gives_something_else_is_refused() {
    let language = load("tree.k");
    let (mut side, program) = language.program("uint32 f(uint32 a) { return a & 0; }");
    let options =
        Options { solver: Path::new("z3"), limits: Limits::default(), save_queries: None };
    let mut interrupted = || false;
    let mut question = Question::new(&options, Rules::default(), &mut interrupted);
    question.begin(&mut side, program).unwrap();
    let zero = question.confirm(&mut side, program, (&BigUint::ZERO, 0));
    assert!(zero.is_ok());
    let one = question.confirm(&mut side, program, (&BigUint::from(1u32), 0));
    assert!(one.unwrap_err().reason.contains("gives something else"));
}
