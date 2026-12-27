//! Computes every built-in operation on edge values, and compares each result with the real K's.

mod common;

use common::{LIMITS, engine, folder, read, store};
use ferrule_engine::{Engine, Limit, Stop};
use ferrule_kore::SortKind;
use ferrule_term::{Store, TermId, View};
use num_bigint::BigInt;
use std::collections::BTreeMap;

/// What an operation gives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Answer {
    Value(TermId),
    Undefined,
    /// The result wouldn't fit into the memory.
    TooLarge,
    /// K has printed something that isn't a term.
    Broken,
}
use Answer::{Broken, TooLarge, Undefined, Value};

/// An operation applied to some values, and what both make of it.
struct Case<'a> {
    engine: &'a Engine,
    store: &'a Store,
    hook: &'a str,
    args: Vec<TermId>,
    /// The arguments that are integers or machine integers, both read without a sign.
    numbers: Vec<BigInt>,
    /// The number of bits of the machine integers.
    width: u32,
    theirs: Answer,
    ours: Answer,
}

/// Whether a case is one of those where Ferrule differs from K on purpose.
type Condition = fn(&Case) -> bool;

/// Where Ferrule differs from K's compiled code on purpose. K's manual agrees with Ferrule in each
/// of these cases, or it leaves the result open.
const ON_PURPOSE: &[(&str, Condition)] = &[
    ("K runs out of memory, which looks as if the result was undefined", |case| {
        (case.theirs, case.ours) == (Undefined, TooLarge)
    }),
    ("the sets and maps of K keep another order", |case| {
        case.is(&["MAP.keys_list", "MAP.values", "SET.set2list"])
            && case.items(case.theirs) == case.items(case.ours)
    }),
    ("K shifts by the width or more as the processor happens to do it", |case| {
        case.is(&["MINT.shl", "MINT.ashr", "MINT.lshr"])
            && case.only_theirs()
            && case.numbers[1] >= case.width.into()
    }),
    ("K divides numbers of 256 bits by zero, and the smallest one by -1", |case| {
        case.is(&["MINT.sdiv", "MINT.srem", "MINT.udiv", "MINT.urem"])
            && case.only_theirs()
            && case.width == 256
            && (case.numbers[1] == BigInt::ZERO || case.numbers == [power(255), power(256) - 1])
    }),
    ("K reads a place from 2^63 on as a negative one", |case| {
        case.is(&["LIST.getMInt", "BYTES.replaceAtMInt"])
            && case.only_theirs()
            && case.numbers[0] >= power(63)
    }),
    ("K reads only the lowest 64 bits of a length", |case| {
        case.is(&["BYTES.padLeftMInt", "BYTES.padRightMInt", "BYTES.int2bytes"])
            && case.ours == TooLarge
            && case.numbers[0] >= power(64)
    }),
    ("K doesn't look at the byte if there is nothing to fill", |case| {
        case.is(&["BYTES.padLeft", "BYTES.padRight", "BYTES.padLeftMInt", "BYTES.padRightMInt"])
            && case.only_theirs()
            && case.theirs == Value(case.args[0])
            && !(BigInt::ZERO..power(8)).contains(case.last())
    }),
    ("K reads only the lowest 64 bits of a byte", |case| {
        case.hook == "BYTES.memset" && case.only_theirs() && case.numbers[2] >= power(64)
    }),
    ("K takes a negative length for a positive one", |case| {
        case.hook == "BYTES.int2bytes" && case.only_theirs() && case.numbers[0] < BigInt::ZERO
    }),
    ("K gives ff for the bytes of a negative number whose lowest bytes are all 0", |case| {
        case.hook == "BYTES.int2bytes"
            && case.ours != Undefined
            && case.numbers[1] < BigInt::ZERO
            && u32::try_from(&case.numbers[0])
                .is_ok_and(|length| &case.numbers[1] % power(8 * length) == BigInt::ZERO)
    }),
    ("K leaves out what is beyond the end of a list", |case| {
        case.is(&["LIST.updateAll", "LIST.fill"]) && case.only_theirs()
    }),
    ("K takes bits from a negative place, or a negative number of them", |case| {
        case.is(&["INT.bitRange", "INT.signExtendBitRange"])
            && case.only_theirs()
            && (case.numbers[1] < BigInt::ZERO || case.numbers[2] < BigInt::ZERO)
    }),
    ("K has the sign of a number even in none of its bits", |case| {
        case.hook == "INT.signExtendBitRange"
            && case.numbers[0] < BigInt::ZERO
            && case.numbers[1] >= power(63)
            && case.numbers[2] == BigInt::ZERO
    }),
    ("K takes no more than 2^63 bits, however few of them are set", |case| {
        case.is(&["INT.bitRange", "INT.signExtendBitRange"])
            && case.theirs == Undefined
            && case.numbers[2] >= power(63)
    }),
    ("K writes numbers in bases that don't exist", |case| {
        case.is(&["STRING.base2string", "STRING.string2base"])
            && case.only_theirs()
            && !(BigInt::from(2)..=BigInt::from(36)).contains(case.last())
    }),
    ("K reads a number after white space", |case| {
        case.is(&["STRING.string2int", "STRING.string2base"])
            && case.only_theirs()
            && matches!(case.store.view(case.args[0]), View::String(text) if text.starts_with(' '))
    }),
    ("K has only the first 256 characters", |case| {
        case.hook == "STRING.chr" && case.theirs == Undefined && case.numbers[0] >= power(8)
    }),
];

fn power(exponent: u32) -> BigInt {
    BigInt::from(1) << exponent
}

impl Case<'_> {
    /// Why Ferrule differs from K here. There is no reason if that is a mistake.
    fn reason(&self) -> Option<&'static str> {
        ON_PURPOSE.iter().find(|(_, applies)| applies(self)).map(|(reason, _)| *reason)
    }

    fn is(&self, hooks: &[&str]) -> bool {
        hooks.contains(&self.hook)
    }

    /// Whether K has something for it, although it isn't defined.
    fn only_theirs(&self) -> bool {
        self.ours == Undefined && self.theirs != Undefined
    }

    fn last(&self) -> &BigInt {
        self.numbers.last().expect("this operation takes numbers")
    }

    /// The items of a list, in the order of their numbers.
    fn items(&self, answer: Answer) -> Vec<TermId> {
        let Value(term) = answer else { return Vec::new() };
        let View::List { items, .. } = self.store.view(term) else { return Vec::new() };
        let mut items = items.to_vec();
        items.sort_unstable();
        items
    }

    fn show(&self, answer: Answer) -> String {
        match answer {
            Value(term) => self.engine.definition().print(self.store, term).to_string(),
            other => format!("{other:?}"),
        }
    }
}

impl<'a> Case<'a> {
    /// Computes one line of `results.txt`.
    fn new(engine: &'a Engine, store: &'a mut Store, line: &str) -> Case<'a> {
        let (call, result) = line.split_once('\t').expect("a line has two columns");
        let (ours, hook, args) = compute(engine, store, call);
        let theirs = match result {
            "undefined" => Undefined,
            term => {
                let term = engine.definition().parse_term(store, "results.txt", term);
                term.map_or(Broken, Value)
            }
        };
        let (numbers, width) = numbers(engine, store, &args);
        Case { engine, store, hook, args, numbers, width, theirs, ours }
    }
}

/// What Ferrule makes of a call, with the name of the operation and its arguments.
fn compute<'a>(
    engine: &'a Engine,
    store: &mut Store,
    call: &str,
) -> (Answer, &'a str, Vec<TermId>) {
    let definition = engine.definition();
    let call = match definition.parse_term(store, "results.txt", call) {
        Ok(call) => call,
        // Data has to make sense already when it is read.
        Err(error) if error.message == "a key appears twice in this map" => {
            return (Undefined, "", Vec::new());
        }
        Err(error) => panic!("{error}"),
    };
    let (hook, args) = match store.view(call) {
        View::App { symbol, args } => (definition.symbol(symbol).hook.as_deref(), args.to_vec()),
        // What only builds a list, a set or a map is done as soon as it is read.
        _ => (None, Vec::new()),
    };
    let answer = match engine.evaluate(store, call, LIMITS, &mut || false) {
        Ok(value) => Value(value),
        Err(Stop::Undefined(_)) => Undefined,
        Err(Stop::Limit(Limit::Memory)) => TooLarge,
        // An operation that Ferrule doesn't have is a mistake here.
        Err(stop) => panic!("{}", stop.explain(definition, store)),
    };
    (answer, hook.unwrap_or_default(), args)
}

/// The arguments that are numbers, and how many bits the machine integers have. Those are written
/// as conversions from integers, because K misreads its own long ones.
fn numbers(engine: &Engine, store: &Store, args: &[TermId]) -> (Vec<BigInt>, u32) {
    let definition = engine.definition();
    let (mut numbers, mut width) = (Vec::new(), 0);
    for &arg in args {
        let mut number = arg;
        if let View::App { symbol, args: &[from] } = store.view(arg)
            && let SortKind::Bits(bits) = definition.sort(definition.symbol(symbol).result).kind
        {
            (number, width) = (from, bits);
        }
        if let View::Int(number) = store.view(number) {
            numbers.push(number.to_big().into_owned());
        }
    }
    (numbers, width)
}

#[test]
fn builtins_give_what_k_gives() {
    let engine = &engine("builtins");
    let text = read(&folder("builtins").join("results.txt"));
    // A line that starts with this mark names an operation that K can't compute.
    let lines: Vec<&str> = text.lines().filter(|line| !line.starts_with('#')).collect();
    let mut differences: BTreeMap<Option<&str>, Vec<String>> = BTreeMap::new();
    for line in &lines {
        let mut store = store(engine);
        let case = Case::new(engine, &mut store, line);
        if case.ours != case.theirs {
            let cases = differences.entry(case.reason()).or_default();
            cases.push(format!("{line}\n    ours: {}", case.show(case.ours)));
        }
    }
    if let Some(wrong) = differences.get(&None) {
        panic!("{} of {} results are wrong, such as\n{}", wrong.len(), lines.len(), wrong[0]);
    }
    for (reason, _) in ON_PURPOSE {
        let cases = differences.get(&Some(*reason)).map_or(0, Vec::len);
        println!("{cases} times, {reason}");
        assert_ne!(cases, 0, "this never happens any more: {reason}");
    }
}
