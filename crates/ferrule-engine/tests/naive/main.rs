//! Checks the compiled rules against a plain matcher that tries everything.
//!
//! Random rules rewrite random configurations. The plain matcher says which steps are possible,
//! and the engine has to find exactly those.

mod plain;
mod random;

use ferrule_engine::{Engine, Reach, SearchError, Stop};
use ferrule_kore::SortKind;
use ferrule_term::{Store, TermId, View};
use plain::{Bindings, LIMITS, Plain, variables};
use proptest::collection::vec;
use proptest::prelude::*;
use random::{
    BLANK, Builder, Condition, Exp, RandomRule, Side, Val, definition, exp, rule, side,
    similar_rules, symbol, val, write_rule,
};
use std::collections::HashSet;
use std::sync::Arc;

/// Some rules, and the store of a question about them.
struct Case {
    engine: Engine,
    store: Store,
    /// What to show when they disagree.
    shown: String,
}

impl Case {
    fn new(rules: &[RandomRule]) -> Case {
        let shown: String = rules.iter().map(write_rule).collect();
        let engine = Engine::new(definition(&shown));
        let engine = engine.unwrap_or_else(|refusal| panic!("{refusal}\n{shown}"));
        let store = Store::above(Arc::clone(&engine.definition().store));
        Case { engine, store, shown }
    }

    fn plain(&mut self) -> Plain<'_> {
        Plain { engine: &self.engine, store: &mut self.store }
    }

    /// A pattern whose variables are replaced by values.
    fn fill(&mut self, pattern: TermId, bindings: &Bindings) -> TermId {
        let term = self.plain().replace(pattern, bindings);
        // `#as` is only for patterns, so its two sides become one again.
        without_names(&mut self.store, term)
    }

    /// Compares one step from `open` with the plain matcher. What comes out has to be right for
    /// the values that the unknowns in it have in `unknowns`. Says whether there was anything to
    /// compare: a configuration that isn't defined has no steps.
    fn compare(&mut self, open: TermId, unknowns: &[Exp]) -> Result<bool, TestCaseError> {
        let definition = self.engine.definition();
        let text = definition.print(&self.store, open).to_string();
        // An input with the same key twice makes no sense, and is refused here.
        let Ok(open) = definition.parse_term(&mut self.store, "open", &text) else {
            return Ok(false);
        };
        let bindings = choose_values(&mut self.store, open, unknowns, Some(HashSet::new()));
        let Some(start) = self.plain().value(open, &bindings) else { return Ok(false) };
        let expected = self.plain().steps(start);
        let known = self.engine.definition().print(&self.store, start).to_string();
        self.shown = format!("{text}\n{known}\n{}", self.shown);
        self.compare_run(open, &bindings, &expected)?;
        self.compare_search(open, &bindings, (start, &expected))?;
        Ok(true)
    }

    fn compare_run(
        &mut self,
        open: TermId,
        bindings: &Bindings,
        expected: &HashSet<Option<TermId>>,
    ) -> Result<(), TestCaseError> {
        let shown = self.shown.clone();
        match self.engine.run(&mut self.store, open, 1, LIMITS, &mut || false) {
            Ok(run) if run.finished => prop_assert!(expected.is_empty(), "{shown}"),
            Ok(run) => {
                let end = self.plain().value(run.term, bindings);
                prop_assert!(expected.contains(&end), "{shown}");
            }
            Err(stop) => self.may_stop(stop, bindings, expected)?,
        }
        Ok(())
    }

    fn compare_search(
        &mut self,
        open: TermId,
        bindings: &Bindings,
        (start, expected): (TermId, &HashSet<Option<TermId>>),
    ) -> Result<(), TestCaseError> {
        let reach = Reach { depth: 1, ..Reach::default() };
        match self.engine.search(&mut self.store, open, reach, LIMITS, &mut || false) {
            Ok(found) => {
                let found: Vec<_> =
                    found.into_iter().map(|term| self.plain().value(term, bindings)).collect();
                // A configuration that no rule fits, or that turns into itself, is its own end.
                let others = |ends: &mut dyn Iterator<Item = Option<TermId>>| {
                    ends.filter(|&end| end != Some(start)).collect::<HashSet<_>>()
                };
                let found = others(&mut found.into_iter());
                let expected = others(&mut expected.iter().copied());
                prop_assert_eq!(found, expected, "{}", self.shown);
            }
            Err(SearchError::Stop(stop)) => self.may_stop(stop, bindings, expected)?,
            Err(SearchError::Refusal(refusal)) => panic!("{refusal}"),
        }
        Ok(())
    }

    /// It may stop where a step isn't defined, or where it depends on an unknown.
    fn may_stop(
        &self,
        stop: Stop,
        bindings: &Bindings,
        expected: &HashSet<Option<TermId>>,
    ) -> Result<(), TestCaseError> {
        match stop {
            Stop::Undefined(_) => prop_assert!(expected.contains(&None), "{}", self.shown),
            Stop::Unknown(_) if !bindings.is_empty() => {}
            stop => panic!("{}", stop.explain(self.engine.definition(), &self.store)),
        }
        Ok(())
    }
}

/// Starts from a configuration without unknowns.
fn check(rules: &[RandomRule], from: &Side, values: &[Exp]) -> Result<bool, TestCaseError> {
    let mut case = Case::new(rules);
    let pattern = Builder { store: &mut case.store, allowed: None }.side(from);
    let bindings = choose_values(&mut case.store, pattern, values, Some(HashSet::new()));
    let start = case.fill(pattern, &bindings);
    case.compare(start, &[Exp::A])
}

/// Starts from a configuration with unknowns. Only what a single part of it uses may be unknown.
/// With more unknowns, nearly every run would stop before it has decided anything.
fn check_unknowns(
    rules: &[RandomRule],
    from: &Side,
    part: usize,
    values: &[Exp],
    unknowns: &[Exp],
) -> Result<bool, TestCaseError> {
    let mut case = Case::new(rules);
    let pattern = Builder { store: &mut case.store, allowed: None }.side(from);
    let mut bindings = choose_values(&mut case.store, pattern, values, None);
    let known = choose_values(&mut case.store, pattern, values, Some(HashSet::new()));
    let mut used = HashSet::new();
    let View::App { args, .. } = case.store.view(pattern) else {
        unreachable!("it has four parts")
    };
    for (_, &other) in args.iter().enumerate().filter(|(place, _)| *place != part) {
        variables(&case.store, other, &mut used);
    }
    bindings.extend(used.into_iter().map(|variable| (variable, known[&variable])));
    let open = case.fill(pattern, &bindings);
    case.compare(open, unknowns)
}

/// A value for each variable of a pattern. It has only those variables itself that are `allowed`.
fn choose_values(
    store: &mut Store,
    pattern: TermId,
    values: &[Exp],
    allowed: Option<HashSet<TermId>>,
) -> Bindings {
    let mut found = HashSet::new();
    variables(store, pattern, &mut found);
    let mut found: Vec<TermId> = found.into_iter().collect();
    found.sort_unstable();
    let mut builder = Builder { store, allowed };
    let values: Vec<TermId> = values.iter().map(|value| builder.exp(value)).collect();
    let value = |(place, variable)| (variable, choose_value(store, variable, &values, place));
    found.into_iter().enumerate().map(value).collect()
}

/// The value for one variable. Others get other ones, as far as there are enough.
fn choose_value(store: &mut Store, variable: TermId, values: &[TermId], place: usize) -> TermId {
    let sort = BLANK.sort_of(store, variable);
    let (one, two) = (values[place % values.len()], values[(place + 1) % values.len()]);
    let value = match BLANK.sort(sort).kind {
        SortKind::Map(_) => store.app(symbol("entry"), &[one, two]),
        SortKind::Set(_) => store.app(symbol("member"), &[one]),
        SortKind::List(_) => store.app(symbol("item"), &[one]),
        _ => one,
    };
    if BLANK.is_subsort(BLANK.sort_of(store, value), sort) {
        value
    } else {
        store.small_int(place as i64 % 3)
    }
}

fn without_names(store: &mut Store, term: TermId) -> TermId {
    match store.view(term) {
        View::App { symbol, args } => {
            let args = args.to_vec();
            let args: Vec<TermId> = args.into_iter().map(|arg| without_names(store, arg)).collect();
            if symbol == BLANK.both { args[0] } else { store.app(symbol, &args) }
        }
        _ => term,
    }
}

const E: Exp = Exp::Any(0);

fn empty() -> Side {
    Side { exp: E, map: (vec![], false), set: (vec![], false), list: (vec![], false, vec![]) }
}

fn with_map(entries: Vec<(Exp, Exp)>, rest: bool) -> Side {
    Side { map: (entries, rest), ..empty() }
}

fn with_set(items: Vec<Exp>, rest: bool) -> Side {
    Side { set: (items, rest), ..empty() }
}

fn plain_rule(left: &Side, right: &Side) -> RandomRule {
    let (left, right) = (left.clone(), right.clone());
    RandomRule { left, right, requires: Condition::Always, priority: 50 }
}

// The next three are the smallest cases of mistakes that the random tests below have found. They
// would find them again, but not in every run.

#[test]
fn a_name_for_something_that_has_this_name_already() -> Result<(), TestCaseError> {
    let named = || Exp::Named(Box::new(E), 0);
    let pair = Exp::Pair(Box::new(E), Box::new(named()));
    for left in [
        with_set(vec![named()], false),
        Side { list: (vec![], true, vec![named()]), ..empty() },
        Side { list: (vec![pair], false, vec![]), ..empty() },
    ] {
        assert!(check(&[plain_rule(&left, &empty())], &left, &[E])?);
    }
    Ok(())
}

#[test]
fn a_right_side_with_the_same_key_twice() -> Result<(), TestCaseError> {
    let one = with_map(vec![(E, E)], true);
    let two = with_map(vec![(E, E), (E, E)], true);
    assert!(check(&[plain_rule(&one, &two)], &one, &[Exp::Value(Val::B), Exp::A])?);
    let constant = with_map(vec![(Exp::A, Exp::A), (Exp::A, Exp::A)], false);
    assert!(check(&[plain_rule(&empty(), &constant)], &empty(), &[E])?);
    Ok(())
}

#[test]
fn a_set_with_two_items_that_may_be_the_same_one() -> Result<(), TestCaseError> {
    let same = [Exp::Value(Val::Pair(Box::new(Val::B), Box::new(Val::AnyInt(0))))];
    let (one, more) = (with_set(vec![E], false), with_set(vec![E], true));
    let others = plain_rule(&more, &with_set(vec![], true));
    assert!(check_unknowns(&[others], &more, 2, &same, &[Exp::A])?);
    let rules = [plain_rule(&one, &empty()), plain_rule(&more, &with_map(vec![(E, E)], false))];
    assert!(check_unknowns(&rules, &more, 2, &same, &[Exp::A])?);
    Ok(())
}

/// For the items of maps, sets and lists. Two of them are hard to tell apart when both are unknown.
fn mostly_variables() -> impl Strategy<Value = Exp> + Clone {
    prop_oneof![3 => (0..3usize).prop_map(Exp::Any), 1 => exp()]
}

/// Mostly something of the smaller sort. Where any expression could stand, nearly every question
/// depends on what it is.
fn value_or_unknown() -> impl Strategy<Value = Exp> {
    prop_oneof![1 => exp(), 4 => val().prop_map(Exp::Value)]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, ..ProptestConfig::default() })]

    /// The configuration is made from the left side of one of the rules, so that many rules fit.
    #[test]
    fn the_compiled_rules_find_the_same_steps(
        rules in prop_oneof![vec(rule(exp()), 1..6), similar_rules(exp())],
        which in any::<prop::sample::Index>(),
        values in vec(exp(), 1..5),
    ) {
        check(&rules, &rules[which.index(rules.len())].left, &values)?;
    }

    #[test]
    fn they_agree_on_unrelated_configurations_too(
        rules in vec(rule(exp()), 1..4),
        from in side(exp()),
        values in vec(exp(), 1..5),
    ) {
        check(&rules, &from, &values)?;
    }

    #[test]
    fn a_step_with_unknowns_is_right_for_all_their_values(
        rules in similar_rules(mostly_variables()),
        which in any::<prop::sample::Index>(),
        part in 0..4usize,
        values in vec(value_or_unknown(), 1..5),
        unknowns in vec(exp(), 1..4),
    ) {
        let from = &rules[which.index(rules.len())].left;
        check_unknowns(&rules, from, part, &values, &unknowns)?;
    }
}
