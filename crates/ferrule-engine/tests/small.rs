//! Small functions and rules, written by hand. They show what the engine does, where it stops and
//! what it refuses.

use ferrule_engine::{Engine, Input, Limits, Reach, Run, Stop};
use ferrule_kore::Definition;
use ferrule_term::{Store, TermId};
use proptest::prelude::*;
use std::sync::Arc;
use std::time::Duration;

const SIGNATURE: &str = r#"
  sort SortKItem{} []
  sort SortState{} []
  sort SortKConfigVar{} [token{}(), hasDomainValues{}()]
  hooked-sort SortInt{} [hook{}("INT.Int")]
  hooked-sort SortBool{} [hook{}("BOOL.Bool")]
  hooked-sort SortList{} [hook{}("LIST.List"), unit{}(none{}()), element{}(item{}()), concat{}(both{}())]
  hooked-sort SortMap{} [hook{}("MAP.Map"), unit{}(empty{}()), element{}(entry{}()), concat{}(maps{}())]
  symbol inj{From, To}(From) : To [sortInjection{}()]
  symbol state{}(SortInt{}) : SortState{} [constructor{}()]
  symbol start{}(SortMap{}) : SortState{} [function{}()]
  symbol coin{}() : SortState{} [constructor{}()]
  symbol sum{}(SortInt{}) : SortInt{} [function{}()]
  symbol down{}(SortInt{}) : SortInt{} [function{}()]
  symbol grow{}(SortList{}) : SortList{} [function{}()]
  symbol swap{}(SortList{}) : SortList{} [function{}()]
  symbol total{}(SortMap{}) : SortInt{} [function{}()]
  symbol nothing{}() : SortInt{} [function{}()]
  hooked-symbol random{}(SortInt{}) : SortInt{} [function{}(), hook{}("INT.rand")]
  hooked-symbol plus{}(SortInt{}, SortInt{}) : SortInt{} [function{}(), hook{}("INT.add")]
  hooked-symbol greater{}(SortInt{}, SortInt{}) : SortBool{} [function{}(), hook{}("INT.gt")]
  hooked-symbol none{}() : SortList{} [function{}(), hook{}("LIST.unit")]
  hooked-symbol item{}(SortKItem{}) : SortList{} [function{}(), hook{}("LIST.element")]
  hooked-symbol both{}(SortList{}, SortList{}) : SortList{} [function{}(), hook{}("LIST.concat")]
  hooked-symbol empty{}() : SortMap{} [function{}(), hook{}("MAP.unit")]
  hooked-symbol entry{}(SortKItem{}, SortKItem{}) : SortMap{} [function{}(), hook{}("MAP.element")]
  hooked-symbol maps{}(SortMap{}, SortMap{}) : SortMap{} [function{}(), hook{}("MAP.concat")]
  axiom{R} \top{R}() [subsort{SortInt{}, SortKItem{}}()]
  axiom{R} \top{R}() [subsort{SortKConfigVar{}, SortKItem{}}()]
"#;

const N: &str = "VarN:SortInt{}";
const ZERO: &str = r#"\dv{SortInt{}}("0")"#;
const LESS: &str = r#"plus{}(VarN:SortInt{}, \dv{SortInt{}}("-1"))"#;
const POSITIVE: &str = r#"greater{}(VarN:SortInt{}, \dv{SortInt{}}("0"))"#;
const ALWAYS: &str = r#"\dv{SortBool{}}("true")"#;
const LISTS: (&str, &str) = ("SortList{}", "SortList{}");
/// A list with at least two items, and the same list with both ends changed over.
const ENDS: &str =
    r#"both{}(both{}(item{}(VarA:SortKItem{}), VarL:SortList{}), item{}(VarB:SortKItem{}))"#;
const SWAPPED: &str =
    r#"both{}(item{}(VarB:SortKItem{}), both{}(VarL:SortList{}, item{}(VarA:SortKItem{})))"#;
/// Any entry of a map, and what a sum over the whole map makes of it.
const ENTRY: &str = r#"
  maps{}(entry{}(VarK:SortKItem{}, inj{SortInt{}, SortKItem{}}(VarN:SortInt{})), VarM:SortMap{})"#;
const SUM: &str = "plus{}(VarN:SortInt{}, total{}(VarM:SortMap{}))";
/// The entry of the program in the map that the first configuration is made from.
const PROGRAM: &str = r#"
  maps{}(
    entry{}(
      inj{SortKConfigVar{}, SortKItem{}}(\dv{SortKConfigVar{}}("$PGM")),
      inj{SortInt{}, SortKItem{}}(VarN:SortInt{})),
    VarOthers:SortMap{})"#;

/// `NAME(PATTERN) => RIGHT requires CONDITION`, as K writes it for a function from one sort to
/// another.
fn equation(
    (from, to): (&str, &str),
    name: &str,
    pattern: &str,
    right: &str,
    condition: &str,
) -> String {
    format!(
        "axiom{{R}} \\implies{{R}}(\\and{{R}}(\
           \\equals{{SortBool{{}}, R}}({condition}, \\dv{{SortBool{{}}}}(\"true\")), \
           \\and{{R}}(\\in{{{from}, R}}(X0:{from}, {pattern}), \\top{{R}}())), \
         \\equals{{{to}, R}}({name}{{}}(X0:{from}), \\and{{{to}}}({right}, \\top{{{to}}}()))) []\n"
    )
}

/// `LEFT => RIGHT requires CONDITION` for whole states, perhaps with a priority.
fn rewrite(left: &str, right: &str, condition: &str, attributes: &str) -> String {
    let sort = "SortState{}";
    format!(
        "axiom{{}} \\rewrites{{{sort}}}(\\and{{{sort}}}({left}, \
           \\equals{{SortBool{{}}, {sort}}}({condition}, \\dv{{SortBool{{}}}}(\"true\"))), \
         \\and{{{sort}}}({right}, \\top{{{sort}}}())) [{attributes}]\n"
    )
}

/// The functions count down to zero. Below it, one of them isn't defined, and the other never ends.
fn rules() -> String {
    let int = ("SortInt{}", "SortInt{}");
    let list = "VarL:SortList{}";
    let twice = format!("both{{}}({list}, {list})");
    [
        equation(int, "sum", ZERO, ZERO, ALWAYS),
        equation(int, "sum", N, &format!("plus{{}}({N}, sum{{}}({LESS}))"), POSITIVE),
        equation(int, "down", N, &format!("down{{}}({LESS})"), POSITIVE),
        equation(int, "down", ZERO, ZERO, ALWAYS),
        equation(int, "down", r#"\dv{SortInt{}}("-1")"#, &down("-1"), ALWAYS),
        equation(LISTS, "grow", list, &format!("grow{{}}({twice})"), ALWAYS),
        equation(("SortMap{}", "SortState{}"), "start", PROGRAM, "state{}(VarN:SortInt{})", ALWAYS),
        equation(LISTS, "swap", ENDS, SWAPPED, ALWAYS),
        equation(("SortMap{}", "SortInt{}"), "total", "empty{}()", ZERO, ALWAYS),
        equation(("SortMap{}", "SortInt{}"), "total", ENTRY, SUM, ALWAYS),
        rewrite(&format!("state{{}}({N})"), &format!("state{{}}({LESS})"), POSITIVE, ""),
        rewrite("coin{}()", &state(-1), ALWAYS, ""),
        rewrite("coin{}()", &state(-2), ALWAYS, ""),
        rewrite("coin{}()", &state(-3), ALWAYS, r#"priority{}("60")"#),
    ]
    .concat()
}

fn text(more: &str) -> String {
    let start = "topCellInitializer{}(start{}())";
    format!("[{start}]\nmodule TEST\n{more}{SIGNATURE}{}endmodule []\n", rules())
}

fn definition(more: &str) -> Definition {
    let definition = Definition::from_kore("small.kore", &text(more));
    definition.unwrap_or_else(|error| panic!("{error}"))
}

fn engine() -> Engine {
    Engine::new(definition("")).unwrap_or_else(|refusal| panic!("{refusal}"))
}

fn down(from: &str) -> String {
    format!("down{{}}(\\dv{{SortInt{{}}}}(\"{from}\"))")
}

fn sum(to: &str) -> String {
    format!("sum{{}}(\\dv{{SortInt{{}}}}(\"{to}\"))")
}

fn state(number: i64) -> String {
    format!("state{{}}(\\dv{{SortInt{{}}}}(\"{number}\"))")
}

/// A number where any item can be.
fn item(number: i64) -> String {
    format!("inj{{SortInt{{}}, SortKItem{{}}}}(\\dv{{SortInt{{}}}}(\"{number}\"))")
}

fn list(numbers: &[i64]) -> String {
    let items = numbers.iter().map(|&number| format!("item{{}}({})", item(number)));
    items.reduce(|list, item| format!("both{{}}({list}, {item})")).unwrap_or("none{}()".to_owned())
}

/// What a question gives, as text.
fn ask(
    engine: &Engine,
    question: &str,
    limits: Limits,
    answer: impl Fn(&Engine, &mut Store, TermId, Limits) -> Result<TermId, Stop>,
) -> Result<String, String> {
    let definition = engine.definition();
    let store = &mut Store::above(Arc::clone(&definition.store));
    let question = definition.parse_term(store, "question", question).unwrap();
    match answer(engine, store, question, limits) {
        Ok(term) => Ok(definition.print(store, term).to_string()),
        Err(stop) => Err(stop.explain(definition, store).to_string()),
    }
}

fn evaluate(question: &str, limits: Limits) -> Result<String, String> {
    ask(&engine(), question, limits, |engine, store, term, limits| {
        engine.evaluate(store, term, limits, &mut || false)
    })
}

fn int(value: i64) -> Result<String, String> {
    Ok(format!("\\dv{{SortInt{{}}}}(\"{value}\")"))
}

#[test]
fn a_function_uses_the_first_rule_that_fits() {
    assert_eq!(evaluate(&sum("10"), Limits::default()), int(55));
    assert_eq!(evaluate(&down("10"), Limits::default()), int(0));
}

#[test]
fn a_deep_recursion_needs_no_deep_stack() {
    assert_eq!(evaluate(&sum("1000000"), Limits::default()), int(500_000_500_000));
}

#[test]
fn a_pattern_takes_a_list_apart_from_both_ends() {
    let swap =
        |numbers: &[i64]| evaluate(&format!("swap{{}}({})", list(numbers)), Limits::default()).ok();
    let printed = |numbers: &[i64]| evaluate(&list(numbers), Limits::default()).ok();
    assert_eq!(swap(&[1, 2, 3, 4]), printed(&[4, 2, 3, 1]));
    assert_eq!(swap(&[1, 2]), printed(&[2, 1]));
    assert_eq!(swap(&[1]), None, "both ends would be the same item");
}

#[test]
fn a_pattern_takes_any_entry_out_of_a_map() {
    let entries = [(1, 10), (2, 20), (3, 30)];
    let entry = |(key, value)| format!("entry{{}}({}, {})", item(key), item(value));
    let map = entries.map(entry).join(", ");
    let question = format!("total{{}}(\\left-assoc{{}}(maps{{}}({map})))");
    assert_eq!(evaluate(&question, Limits::default()), int(60));
    assert_eq!(evaluate("total{}(empty{}())", Limits::default()), int(0));
}

/// The parts of an input are put together before anything in them is computed.
#[test]
fn a_function_inside_a_collection_is_computed() {
    let evaluate = |question: &str| evaluate(question, Limits::default());
    let three = format!("inj{{SortInt{{}}, SortKItem{{}}}}({})", sum("2"));
    let many = |item: &str| {
        let items = vec![format!("item{{}}({item})"); 100].join(", ");
        format!("\\left-assoc{{}}(both{{}}({items}))")
    };
    assert_eq!(evaluate(&many(&three)), evaluate(&many(&item(3))));
    let map = |key: &str| {
        format!("maps{{}}(entry{{}}({key}, {three}), entry{{}}({}, {}))", item(4), item(5))
    };
    assert_eq!(evaluate(&map(&three)), evaluate(&map(&item(3))));
    assert_eq!(evaluate(&format!("total{{}}({})", map(&three))), int(8));
    // Only the computed keys turn out to be the same.
    let four =
        format!("inj{{SortInt{{}}, SortKItem{{}}}}(plus{{}}({ZERO}, \\dv{{SortInt{{}}}}(\"4\")))");
    assert!(evaluate(&map(&four)).unwrap_err().starts_with("this has no value: "));
}

#[test]
fn a_reason_names_the_term() {
    let stops = |question: &str| evaluate(question, Limits::default()).unwrap_err();
    assert_eq!(stops(&sum("-2")), r#"this has no value: sum{}(\dv{SortInt{}}("-2"))"#);
    assert_eq!(stops("nothing{}()"), "nothing isn't supported (it has no rules)");
    let random = "random isn't supported (it is the built-in operation INT.rand)";
    assert_eq!(stops(&format!("random{{}}({ZERO})")), random);
    assert_eq!(stops("sum{}(VarX:SortInt{})"), "this isn't known: VarX:SortInt{}");
}

/// Nothing is wrong with a part that a definition has but a run never needs.
#[test]
fn an_operation_that_is_missing_only_matters_when_it_is_reached() {
    let more = r#"
      hooked-symbol choice{}(SortBool{}, SortInt{}, SortInt{}) : SortInt{}
        [function{}(), hook{}("KEQUAL.ite")]
    "#;
    let engine = Engine::new(definition(more)).unwrap();
    let choice = |condition: &str| {
        let question = format!(
            "choice{{}}(\\dv{{SortBool{{}}}}(\"{condition}\"), {ZERO}, random{{}}({ZERO}))"
        );
        ask(&engine, &question, Limits::default(), |engine, store, term, limits| {
            engine.evaluate(store, term, limits, &mut || false)
        })
    };
    assert_eq!(choice("true"), int(0));
    assert!(choice("false").unwrap_err().starts_with("random isn't supported"));
}

/// The names of operations are only text in a definition, and may be on anything.
#[test]
fn an_operation_with_another_form_is_not_the_one_of_that_name() {
    // A subtraction takes two numbers, and this definition has no text.
    let more = r#"
      hooked-symbol half{}(SortInt{}) : SortInt{} [function{}(), hook{}("INT.sub")]
      hooked-symbol digits{}(SortInt{}) : SortInt{} [function{}(), hook{}("STRING.int2string")]
    "#;
    let engine = Engine::new(definition(more)).unwrap();
    for name in ["half", "digits"] {
        let question = format!("{name}{{}}({ZERO})");
        let answer = ask(&engine, &question, Limits::default(), |engine, store, term, limits| {
            engine.evaluate(store, term, limits, &mut || false)
        });
        assert!(answer.unwrap_err().starts_with(&format!("{name} isn't supported")));
    }
}

#[test]
fn a_limit_on_steps_is_exact() {
    // One rule for each number, and one for 0.
    let steps = |steps| Limits { steps, ..Limits::default() };
    for count in [10, 5000] {
        let question = down(&count.to_string());
        assert_eq!(evaluate(&question, steps(count + 1)), int(0));
        let stops = Err("the limit on steps was reached".to_owned());
        assert_eq!(evaluate(&question, steps(count)), stops);
    }
}

#[test]
fn a_function_that_never_ends_reaches_the_limit_on_time() {
    let limits = Limits { time: Duration::from_millis(20), ..Limits::default() };
    let stops = Err("the limit on time was reached".to_owned());
    assert_eq!(evaluate(&down("-1"), limits), stops);
}

#[test]
fn only_what_is_still_needed_counts_as_memory() {
    let limits = Limits { memory: 8 << 20, ..Limits::default() };
    let stops = Err("the limit on memory was reached".to_owned());
    assert_eq!(evaluate(&format!("grow{{}}({})", list(&[1])), limits), stops);
    // This makes many more numbers than there is room for, but needs only one at a time.
    assert_eq!(evaluate(&down("1000000"), limits), int(0));
}

/// A long run cleans up, but only what it has made itself. So does a function, for which no loop is
/// recorded.
#[test]
fn the_terms_of_the_caller_outlive_a_long_run() {
    let engine = engine();
    let store = &mut Store::above(Arc::clone(&engine.definition().store));
    let states = |numbers: [i64; 3], store: &mut Store| {
        numbers.map(|number| engine.definition().parse_term(store, "", &state(number)).unwrap())
    };
    let [start, other, _] = states([100_000, -7, 5], store);
    let limits = Limits { memory: 1 << 20, ..Limits::default() };
    let run = engine.run(store, start, u64::MAX, limits, &mut || false).unwrap();
    assert_eq!([start, other, run.term], states([100_000, -7, 0], store));
    let question = engine.definition().parse_term(store, "", &down("100000")).unwrap();
    engine.evaluate(store, question, limits, &mut || false).unwrap();
    assert_eq!([start, other, run.term], states([100_000, -7, 0], store));
}

#[test]
fn the_caller_can_stop_it() {
    let mut asked = 0;
    let engine = engine();
    let definition = engine.definition();
    let store = &mut Store::above(Arc::clone(&definition.store));
    let endless = definition.parse_term(store, "question", &down("-1")).unwrap();
    let answer = engine.evaluate(store, endless, Limits::default(), &mut || {
        asked += 1;
        asked == 3
    });
    assert_eq!((answer, asked), (Err(Stop::Interrupted), 3));
}

#[test]
fn a_run_ends_at_the_depth_or_when_no_rule_fits() {
    let engine = engine();
    let definition = engine.definition();
    let store = &mut Store::above(Arc::clone(&definition.store));
    let mut state = |number| definition.parse_term(store, "state", &state(number)).unwrap();
    let (three, one, zero) = (state(3), state(1), state(0));
    let mut run =
        |depth| engine.run(store, three, depth, Limits::default(), &mut || false).unwrap();
    assert_eq!(run(0), Run { term: three, steps: 0, finished: false });
    assert_eq!(run(2), Run { term: one, steps: 2, finished: false });
    // Whether it is finished is only known after looking for another rule.
    assert_eq!(run(3), Run { term: zero, steps: 3, finished: false });
    assert_eq!(run(4), Run { term: zero, steps: 3, finished: true });
}

/// Two cells, one inside the other, that hold a number and a total.
fn cells(number: &str, total: &str) -> String {
    format!("outer{{}}(inner{{}}({number}), {total})")
}

/// Adds up numbers in the total. Both sides of the only rule have the same cells outside, so the
/// engine leaves those alone. Gives the last configuration and the number of steps.
fn run_cells(start: &str, depth: u64) -> Result<(String, u64), Stop> {
    let more = r"
      sort SortInner{} []
      symbol inner{}(SortInt{}) : SortInner{} [constructor{}()]
      symbol outer{}(SortInner{}, SortInt{}) : SortState{} [constructor{}()]
    ";
    let added = format!("plus{{}}({N}, VarT:SortInt{{}})");
    let rule = rewrite(&cells(N, "VarT:SortInt{}"), &cells(LESS, &added), POSITIVE, "");
    let text = format!("[]\nmodule TEST\n{more}{SIGNATURE}{rule}endmodule []\n");
    let engine = Engine::new(Definition::from_kore("cells.kore", &text).unwrap()).unwrap();
    let store = &mut Store::above(Arc::clone(&engine.definition().store));
    let start = engine.definition().parse_term(store, "test", start).unwrap();
    let run = engine.run(store, start, depth, Limits::default(), &mut || false)?;
    Ok((engine.definition().print(store, run.term).to_string(), run.steps))
}

#[test]
fn cells_that_every_rule_keeps_are_there_again_at_the_end() {
    let number = |value: i64| int(value).unwrap();
    let start = cells(&number(3), &number(0));
    assert_eq!(run_cells(&start, 2), Ok((cells(&number(1), &number(5)), 2)));
    assert_eq!(run_cells(&start, 9), Ok((cells(&number(0), &number(6)), 3)));
    // No rule is about this form, so nothing happens to it.
    assert_eq!(run_cells("coin{}()", 9), Ok(("coin{}()".to_owned(), 0)));
    // And here it isn't known whether one is.
    for start in [cells(N, ZERO), format!("outer{{}}(VarI:SortInner{{}}, {ZERO})")] {
        assert!(matches!(run_cells(&start, 9), Err(Stop::Unknown(_))), "{start}");
    }
}

/// `Key` is below both `Word` and `Name`, and `Other` shares nothing with them.
const SORTS: &str = r"
  sort SortWord{} []
  sort SortName{} []
  sort SortKey{} []
  sort SortOther{} []
  axiom{R} \top{R}() [subsort{SortKey{}, SortWord{}}()]
  axiom{R} \top{R}() [subsort{SortKey{}, SortName{}}()]
  axiom{R} \top{R}() [subsort{SortWord{}, SortKItem{}}()]
  axiom{R} \top{R}() [subsort{SortName{}, SortKItem{}}()]
  axiom{R} \top{R}() [subsort{SortOther{}, SortKItem{}}()]
  symbol box{}(SortKItem{}) : SortState{} [constructor{}()]
";

/// A value of one sort can be of another one too, if there is something that belongs to both.
#[test]
fn an_unknown_may_belong_to_a_sort_that_shares_something_with_its_own() {
    let boxed = |sort: &str| format!("box{{}}(inj{{{sort}{{}}, SortKItem{{}}}}(VarX:{sort}{{}}))");
    let rule = rewrite(&boxed("SortWord"), "coin{}()", ALWAYS, "");
    let text = format!("[]\nmodule TEST\n{SIGNATURE}{SORTS}{rule}endmodule []\n");
    let engine = Engine::new(Definition::from_kore("sorts.kore", &text).unwrap()).unwrap();
    let steps = |own: &str| {
        let store = &mut Store::above(Arc::clone(&engine.definition().store));
        let start = engine.definition().parse_term(store, "test", &boxed(own)).unwrap();
        engine.run(store, start, 9, Limits::default(), &mut || false).map(|run| run.steps)
    };
    assert_eq!([steps("SortWord"), steps("SortKey"), steps("SortOther")], [Ok(1), Ok(1), Ok(0)]);
    assert!(matches!(steps("SortName"), Err(Stop::Unknown(_))));
}

#[test]
fn a_run_can_start_with_a_program_or_with_a_whole_configuration() {
    let engine = engine();
    let definition = engine.definition();
    let store = &mut Store::above(Arc::clone(&definition.store));
    let two = store.small_int(2);
    let start = engine.start(store, two, Input::Text("what the program can read")).unwrap();
    let run = engine.run(store, start, u64::MAX, Limits::default(), &mut || false).unwrap();
    let end = definition.print(store, run.term).to_string();
    assert_eq!((end, run.steps), (state(0), 2));
    assert_eq!(engine.start(store, run.term, Input::Text("")), Ok(run.term));
    let refused = Err("a whole configuration already has its input");
    assert_eq!(engine.start(store, run.term, Input::Text("more")), refused);
    let refused = Err("the configuration of this definition has no $INPUT");
    assert_eq!(engine.start(store, two, Input::Term(two)), refused);
}

#[test]
fn a_search_finds_every_end_that_a_rule_of_the_best_priority_leads_to() {
    let engine = engine();
    let definition = engine.definition();
    let store = &mut Store::above(Arc::clone(&definition.store));
    let mut search = |from: &str, depth, endings| {
        let from = definition.parse_term(store, "from", from).unwrap();
        let reach = Reach { depth, endings };
        let ends = engine.search(store, from, reach, Limits::default(), &mut || false).unwrap();
        let mut ends: Vec<String> =
            ends.into_iter().map(|end| definition.print(store, end).to_string()).collect();
        ends.sort();
        ends
    };
    assert_eq!(search("coin{}()", u64::MAX, usize::MAX), [state(-1), state(-2)]);
    assert_eq!(search("coin{}()", 0, usize::MAX), ["coin{}()"]);
    assert_eq!(search("coin{}()", u64::MAX, 1).len(), 1);
    assert_eq!(search("coin{}()", 1, 1).len(), 1);
    assert_eq!(search(&state(5), u64::MAX, usize::MAX), [state(0)]);
    assert_eq!(search(&state(5), 2, usize::MAX), [state(3)]);
}

/// The refusal of a definition that has another rule, on line 3.
fn refusal(rule: &str) -> String {
    match Engine::new(definition(rule)) {
        Ok(_) => panic!("it was accepted: {rule}"),
        Err(refusal) => refusal.to_string(),
    }
}

#[test]
fn a_rule_that_cannot_be_compiled_is_refused() {
    let list = |pattern: &str| equation(LISTS, "grow", pattern, "none{}()", ALWAYS);
    let int = |pattern: &str, right: &str| {
        equation(("SortInt{}", "SortInt{}"), "sum", pattern, right, ALWAYS)
    };
    let cases = [
        (int(N, "VarM:SortInt{}"), "the variable M isn't on the left side"),
        (int("down{}(VarN:SortInt{})", ZERO), "down is a function, on a left side"),
        (
            list("both{}(VarA:SortList{}, VarB:SortList{})"),
            "the pattern of a collection may have only one variable for the rest",
        ),
        (
            list("both{}(VarA:SortList{}, grow{}(none{}()))"),
            "this can't be in the pattern of a collection",
        ),
        (rewrite(ZERO, ZERO, ALWAYS, ""), "a rewrite rule has to be about the whole configuration"),
    ];
    for (rule, message) in cases {
        assert_eq!(refusal(&rule), format!("small.kore:3: {message}"));
    }
}

/// A change to a text that is seen as a row of words. The places count from the start, and begin
/// again there after the last one.
#[derive(Clone, Debug)]
enum Change {
    Remove(usize, usize),
    Copy(usize, usize, usize),
    /// Puts the next word of the same kind after the second place in the first one.
    Alike(usize, usize),
    Write(usize, &'static str),
}

fn change() -> impl Strategy<Value = Change> {
    let place = 0usize..10_000;
    let words = [
        "\\dv",
        "\\and",
        "\\in",
        "\\bottom",
        "\\left-assoc",
        "inj",
        "X0",
        "VarN",
        "\"\"",
        "\"-0\"",
        "{",
        "}",
        "(",
        ")",
        ",",
        ":",
        "[",
        "]",
        "R",
        "SortKItem",
        "SortMap",
        "SortList",
        "SortInt",
        "entry",
        "item",
        "plus",
        "sum",
        "priority",
        "\"99999999999999999999\"",
        "owise",
        "simplification",
    ];
    prop_oneof![
        1 => (place.clone(), 1usize..20).prop_map(|(from, count)| Change::Remove(from, count)),
        1 => (place.clone(), 1usize..20, place.clone())
            .prop_map(|(from, count, to)| Change::Copy(from, count, to)),
        20 => (place.clone(), place.clone()).prop_map(|(at, from)| Change::Alike(at, from)),
        1 => (place, prop::sample::select(words.to_vec()))
            .prop_map(|(at, word)| Change::Write(at, word)),
    ]
}

/// Cuts a text into names, strings, spaces and single signs.
fn words(text: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let is_part = |sign: char| sign.is_alphanumeric() || sign == '-';
        let end = match first {
            '"' => rest[1..].find('"').map_or(rest.len(), |end| end + 2),
            '\\' => 1 + rest[1..].find(|sign| !is_part(sign)).unwrap_or(rest.len() - 1),
            _ if is_part(first) => rest.find(|sign| !is_part(sign)).unwrap_or(rest.len()),
            _ => first.len_utf8(),
        };
        words.push(&rest[..end]);
        rest = &rest[end..];
    }
    words
}

/// Puts the next word after `from` in the place of the next name after `at`. Variables, sorts and
/// symbols each begin with their own letters, so it is one of the same kind.
fn put_alike(words: &mut [&str], at: usize, from: usize) {
    let named = |word: &str| word.starts_with(char::is_alphanumeric);
    let Some(at) = (at..words.len()).find(|&at| named(words[at])) else { return };
    let first = &words[at][..1];
    let mut later = words.iter().cycle().skip(from);
    words[at] = later.find(|word| word.starts_with(first)).expect("the word itself is alike");
}

fn apply(change: &Change, words: &mut Vec<&str>) {
    let length = words.len();
    if length < 100 {
        return;
    }
    let range = |from: usize, count: usize| from % length..(from % length + count).min(length);
    match *change {
        Change::Remove(from, count) => drop(words.drain(range(from, count))),
        Change::Copy(from, count, to) => {
            let copy = words[range(from, count)].to_vec();
            drop(words.splice(to % length..to % length, copy));
        }
        Change::Alike(at, from) => put_alike(words, at % length, from % length),
        Change::Write(at, word) => words[at % length] = word,
    }
}

proptest! {
    /// Whatever is wrong with a definition, that is an error and never a crash.
    #[test]
    fn no_mistake_in_a_definition_crashes(changes in prop::collection::vec(change(), 1..4)) {
        let text = text("");
        let mut words = words(&text);
        changes.iter().for_each(|change| apply(change, &mut words));
        let Ok(definition) = Definition::from_kore("changed.kore", &words.concat()) else {
            return Ok(());
        };
        let Ok(engine) = Engine::new(definition) else { return Ok(()) };
        let limits = Limits { steps: 1000, time: Duration::from_secs(5), memory: 16 << 20 };
        let definition = engine.definition();
        for question in [sum("3"), down("2"), state(3), "coin{}()".to_owned()] {
            let store = &mut Store::above(Arc::clone(&definition.store));
            if let Ok(term) = definition.parse_term(store, "question", &question) {
                let run = engine.run(store, term, 10, limits, &mut || false);
                drop(run.map_err(|stop| stop.explain(definition, store).to_string()));
                drop(engine.search(store, term, Reach { depth: 3, endings: 9 }, limits, &mut || false));
            }
        }
    }
}
