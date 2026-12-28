//! Whether two programs mean the same, and whether a rewrite rule is right.

use super::answers::{answer_type, gave_up, to_python};
use super::term::Term;
use crate::known::Part;
use crate::language::Language;
use crate::limits::detached;
use ferrule_check::{Did, Difference, Facts, Match, Pair, Program, Rule, Verdict};
use ferrule_symbolic::{GaveUp, Options};
use ferrule_term::{Store, TermId, View};
use pyo3::prelude::*;

answer_type!(CheckAnswer, "Same", "Different", "GaveUp");

/// A hint for a loop: the place in each program, what has the same value there, and why that can't
/// be used, if it can't.
pub(crate) type Hint = (i64, i64, Vec<(Py<Term>, Py<Term>)>, String);

/// A language, and a store with terms of it.
type Side<'a> = (&'a Language, &'a Store);

/// Compares two programs, whose languages can differ.
pub(crate) fn compare<'py>(
    py: Python<'py>,
    programs: [&Term; 2],
    hints: &[Hint],
    facts: Facts,
    options: Options,
) -> PyResult<CheckAnswer<'py>> {
    let languages = programs.map(|program| &*program.terms.language);
    let [original, proposed] = programs.map(|program| {
        let (store, term) = program.copy();
        Program { engine: program.terms.language.engine(), store, term }
    });
    let mut pair = Pair::new(original, proposed, options);
    pair.facts = facts;
    pair.matching = read_hints(hints, [&mut pair.original.store, &mut pair.proposed.store]);
    let answer = detached(py, |interrupted| ferrule_check::equivalent(&mut pair, interrupted))?;
    let stores = [&pair.original.store, &pair.proposed.store];
    let sides = [0, 1].map(|side: usize| (languages[side], stores[side]));
    let answer = describe(answer, sides, vec![("trusted", Part::texts(pair.trusted))]);
    to_python(py, &programs[0].terms.language, stores[0], answer).map(CheckAnswer)
}

fn read_hints(hints: &[Hint], [first, second]: [&mut Store; 2]) -> Vec<Match> {
    let hints = hints.iter().map(|(original, proposed, variables, problem)| {
        let variables = variables.iter();
        let terms = variables.map(|(a, b)| [a.get().copy_to(first), b.get().copy_to(second)]);
        let terms = terms.collect();
        let variables = if problem.is_empty() { Ok(terms) } else { Err(problem.clone()) };
        Match { places: [*original, *proposed], variables }
    });
    hints.collect()
}

/// Checks a rewrite rule, which is a term that its definition can turn into pairs of programs.
pub(crate) fn check<'py>(
    py: Python<'py>,
    rule: &Term,
    options: Options,
) -> PyResult<CheckAnswer<'py>> {
    let language = &rule.terms.language;
    let (store, term) = rule.copy();
    let mut rule = Rule::new(language.engine(), store, term, options);
    let answer = detached(py, |interrupted| ferrule_check::check_rule(&mut rule, interrupted))?;
    let side = (&**language, &rule.store);
    let mut named = vec![("trusted", Part::texts(rule.trusted))];
    if let Ok(Verdict::Different(_)) = answer {
        named
            .extend([("types", entries(side, rule.types)), ("values", entries(side, rule.values))]);
    }
    to_python(py, language, side.1, describe(answer, [side; 2], named)).map(CheckAnswer)
}

/// The entries of a map as text. Everybody can read `A` and `int32`.
fn entries((language, store): Side, map: Option<TermId>) -> Part {
    let Some(View::Map(map)) = map.map(|map| store.view(map)) else { return Part::dict([]) };
    let show = |term| language.show(store, term);
    Part::dict(store.entries(map).into_iter().map(|(key, value)| (show(key), show(value))))
}

/// An answer about the programs on both sides, with more arguments by their name. Its input is in
/// the first store.
fn describe(
    answer: Result<Verdict, GaveUp>,
    sides: [Side; 2],
    named: Vec<(&'static str, Part)>,
) -> Part {
    match answer {
        Ok(Verdict::Same) => Part::Object("Same", Vec::new(), named),
        Ok(Verdict::Different(found)) => {
            let Difference { input, what, did, at, .. } = *found;
            let place = |number: usize| {
                let at = at[number].map_or(Part::None, |at| Part::Number(at.into()));
                Part::object("Place", [at, Part::Text(words(sides[number], &did[number]))])
            };
            let place = Part::object("Where", [Part::Text(what.to_string()), place(0), place(1)]);
            Part::Object("Different", vec![Part::Term(input), place], named)
        }
        Err(why) => gave_up(why.reason, why.timed_out, named),
    }
}

fn words((language, store): Side, Did { words, term }: &Did) -> String {
    match term {
        Some(term) => format!("{words} {}", language.show(store, *term)),
        None => words.clone(),
    }
}
