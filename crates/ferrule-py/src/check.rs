//! Whether two programs mean the same, and whether a rewrite rule is right.

use crate::answers::{Settings, answer_type, solver, trusting};
use crate::language::{Language, Terms};
use crate::question::Signals;
use crate::term::Term;
use ferrule_check::{Did, Difference, Facts, Match, Pair, Program, Rule, Verdict};
use ferrule_engine::Interrupted;
use ferrule_symbolic::GaveUp;
use ferrule_term::{Store, TermId, View};
use pyo3::inspect::PyStaticExpr;
use pyo3::prelude::*;
use pyo3::types::PyDict;
use pyo3::{type_hint_identifier, type_hint_union};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

answer_type!(CheckAnswer, "Same", "Different", "GaveUp");

/// A hint for a loop: the place in each program, what has the same value there, and why that can't
/// be used, if it can't.
pub(crate) type Hint = (i64, i64, Vec<(Py<Term>, Py<Term>)>, String);

/// Compares two programs, whose languages can differ.
pub(crate) fn compare<'py>(
    py: Python<'py>,
    programs: [&Term; 2],
    hints: &[Hint],
    facts: Facts,
    settings: &Settings,
) -> PyResult<Bound<'py, PyAny>> {
    let solver = solver(py)?;
    let [mut original, mut proposed] = programs.map(|program| {
        let language = &program.terms.language;
        let mut store = language.store();
        let term = program.copy_to(&mut store);
        Program { engine: &language.engine, store, term }
    });
    let hinted = |hint| read_hint(hint, [&mut original.store, &mut proposed.store]);
    let matching = hints.iter().map(hinted).collect();
    let mut pair = Pair {
        original,
        proposed,
        facts,
        matching,
        options: settings.options(&solver),
        trusted: Vec::new(),
        refused: None,
    };
    let answer = detached(py, |interrupted| ferrule_check::equivalent(&mut pair, interrupted))?;
    let original = Terms::new(&programs[0].terms.language, pair.original.store);
    let proposed = Terms::new(&programs[1].terms.language, pair.proposed.store);
    to_python(py, &[&original, &proposed], answer, trusting(py, pair.trusted)?)
}

fn read_hint(
    (original, proposed, variables, problem): &Hint,
    [first, second]: [&mut Store; 2],
) -> Match {
    let terms =
        variables.iter().map(|(a, b)| [a.get().copy_to(first), b.get().copy_to(second)]).collect();
    let variables = if problem.is_empty() { Ok(terms) } else { Err(problem.clone()) };
    Match { places: [*original, *proposed], variables }
}

/// Runs a question while other Python threads go on. Ctrl-C stops it.
pub(crate) fn detached<T: Send>(
    py: Python,
    question: impl FnOnce(Interrupted<'_>) -> T + Send,
) -> PyResult<T> {
    let mut signals = Signals::new();
    let answer = py.detach(|| question(&mut || signals.stop()));
    signals.raised.map_or(Ok(answer), Err)
}

/// Checks a rewrite rule, which is a term that its definition can turn into pairs of programs.
pub(crate) fn check<'py>(
    py: Python<'py>,
    rule: &Term,
    settings: &Settings,
) -> PyResult<Bound<'py, PyAny>> {
    let solver = solver(py)?;
    let language = &rule.terms.language;
    let mut store = language.store();
    let term = rule.copy_to(&mut store);
    let mut rule = Rule {
        engine: &language.engine,
        store,
        term,
        options: settings.options(&solver),
        types: None,
        values: None,
        trusted: BTreeSet::new(),
    };
    let answer = detached(py, |interrupted| ferrule_check::check_rule(&mut rule, interrupted))?;
    let extra = trusting(py, rule.trusted)?;
    if let Ok(Verdict::Different(_)) = answer {
        extra.set_item("types", entries(language, &rule.store, rule.types))?;
        extra.set_item("values", entries(language, &rule.store, rule.values))?;
    }
    let terms = &Terms::new(language, rule.store);
    to_python(py, &[terms, terms], answer, extra)
}

/// The entries of a map as text. Everybody can read `A` and `int32`.
fn entries(language: &Language, store: &Store, map: Option<TermId>) -> BTreeMap<String, String> {
    let Some(View::Map(map)) = map.map(|map| store.view(map)) else { return BTreeMap::new() };
    let show = |term| language.show(store, term);
    store.entries(map).into_iter().map(|(key, value)| (show(key), show(value))).collect()
}

/// Makes an answer of one of the classes in `python/ferrule/_answers.py`, with some named arguments.
fn to_python<'py>(
    py: Python<'py>,
    sides: &[&Arc<Terms>; 2],
    answer: Result<Verdict, GaveUp>,
    extra: Bound<'py, PyDict>,
) -> PyResult<Bound<'py, PyAny>> {
    let class = |name: &str| py.import("ferrule._answers")?.getattr(name);
    match answer {
        Ok(Verdict::Same) => class("Same")?.call((), Some(&extra)),
        Ok(Verdict::Different(found)) => {
            let Difference { input, what, did, at, .. } = *found;
            let place = |number: usize| {
                class("Place")?.call1((at[number], describe(sides[number], &did[number])))
            };
            let place = class("Where")?.call1((what.to_string(), place(0)?, place(1)?))?;
            class("Different")?.call((Term::new(sides[0], input), place), Some(&extra))
        }
        Err(why) => class("GaveUp")?.call((why.reason, why.timed_out), Some(&extra)),
    }
}

fn describe(terms: &Terms, Did { words, term }: &Did) -> String {
    match term {
        Some(term) => format!("{words} {}", terms.language.show(&terms.lock(), *term)),
        None => words.clone(),
    }
}
