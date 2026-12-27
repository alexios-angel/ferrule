//! Prepares rules and their side conditions for a decision tree.
//!
//! K adds a function such as `isExp` for each sort, and every heating and cooling rule asks
//! `isKResult`. Those questions become checks of the tree. So a rule is out as soon as a symbol
//! shows that its condition can't hold, and nothing is called to find out.

use crate::compile::variables;
use ferrule_kore::{Definition, Rule};
use ferrule_term::{SortId, SymbolId, TermId, View};
use std::collections::{HashMap, HashSet};

/// The functions that only test whether something belongs to a sort.
pub(crate) type SortTests = HashMap<SymbolId, SortId>;

/// A rule, and what follows from it alone.
pub(crate) struct Candidate<'d> {
    pub(crate) rule: &'d Rule,
    /// What the side condition says about the sorts of variables.
    pub(crate) sorts: Vec<SortCondition>,
    /// The rest of the side condition. All of it has to hold.
    pub(crate) conditions: Vec<TermId>,
    /// The parts of the left side that have to be kept once they are found: those that the rest of
    /// the rule uses, and variables that occur more than once.
    pub(crate) needed: HashSet<TermId>,
}

/// A variable stands for something that belongs to a sort, or for something that doesn't.
#[derive(Clone, Copy)]
pub(crate) struct SortCondition {
    pub(crate) variable: TermId,
    pub(crate) sort: SortId,
    pub(crate) belongs: bool,
}

impl<'d> Candidate<'d> {
    pub(crate) fn new(definition: &Definition, tests: &SortTests, rule: &'d Rule) -> Candidate<'d> {
        let mut twice = variables(definition, rule.left);
        twice.sort_unstable();
        let (mut sorts, mut conditions) = (Vec::new(), Vec::new());
        for condition in conjuncts(definition, rule.requires) {
            match sort_condition(definition, tests, condition) {
                // Any other variable is a mistake, which is found when the condition is compiled.
                Some(found) if twice.binary_search(&found.variable).is_ok() => sorts.push(found),
                _ => conditions.push(condition),
            }
        }
        let mut needed = parts_with_variables(definition, conditions.iter().copied());
        needed.extend(parts_with_variables(definition, [rule.right]));
        needed.extend(twice.windows(2).filter(|pair| pair[0] == pair[1]).map(|pair| pair[0]));
        Candidate { rule, sorts, conditions, needed }
    }
}

/// Every part of some terms that has a variable in it, the terms themselves included.
fn parts_with_variables(
    definition: &Definition,
    terms: impl IntoIterator<Item = TermId>,
) -> HashSet<TermId> {
    let mut found = HashSet::new();
    let mut pending: Vec<TermId> = terms.into_iter().collect();
    while let Some(term) = pending.pop() {
        if definition.store.has_unknowns(term)
            && found.insert(term)
            && let View::App { args, .. } = definition.store.view(term)
        {
            pending.extend(args);
        }
    }
    found
}

/// The parts of a condition, all of which have to hold.
fn conjuncts(definition: &Definition, condition: TermId) -> Vec<TermId> {
    let mut parts = Vec::new();
    let mut pending = vec![condition];
    while let Some(term) = pending.pop() {
        match definition.store.view(term) {
            View::Bool(true) => {}
            View::App { symbol, args: &[first, second] }
                if matches!(hook(definition, symbol), Some("BOOL.and" | "BOOL.andThen")) =>
            {
                pending.extend([second, first]);
            }
            _ => parts.push(term),
        }
    }
    parts
}

fn hook(definition: &Definition, symbol: SymbolId) -> Option<&str> {
    definition.symbol(symbol).hook.as_deref()
}

/// What a condition says about the sort of a variable, if it says only that.
fn sort_condition(
    definition: &Definition,
    tests: &SortTests,
    condition: TermId,
) -> Option<SortCondition> {
    let View::App { symbol, args: &[arg] } = definition.store.view(condition) else { return None };
    if hook(definition, symbol) == Some("BOOL.not") {
        let inner = sort_condition(definition, tests, arg)?;
        return Some(SortCondition { belongs: !inner.belongs, ..inner });
    }
    let sort = *tests.get(&symbol)?;
    let variable = only_item(definition, arg)?;
    match definition.store.view(variable) {
        // The rest of a collection is never in a register, so nothing could look at its sort.
        View::Unknown { sort: own, .. } if definition.sort(own).kind.collection().is_none() => {
            Some(SortCondition { variable, sort, belongs: true })
        }
        _ => None,
    }
}

/// The item of a K sequence that has just one.
fn only_item(definition: &Definition, sequence: TermId) -> Option<TermId> {
    let View::App { symbol, args: &[item, rest] } = definition.store.view(sequence) else {
        return None;
    };
    let View::App { symbol: end, .. } = definition.store.view(rest) else { return None };
    let names = [symbol, end].map(|symbol| definition.symbol(symbol).name.as_str());
    (names == ["kseq{}", "dotk{}"]).then_some(item)
}

/// The sort that a function tests for. One rule says yes to a single item of that sort, and
/// another one, which comes later, says no to everything.
pub(crate) fn tested_sort(definition: &Definition, rules: &[&Rule]) -> Option<SortId> {
    let &[first, second] = rules else { return None };
    let (yes, no) =
        if first.priority < second.priority { (first, second) } else { (second, first) };
    let answers = [yes.requires, yes.right, no.requires, no.right];
    if answers != [TermId::TRUE, TermId::TRUE, TermId::TRUE, TermId::FALSE]
        || yes.priority == no.priority
    {
        return None;
    }
    let argument = |rule: &Rule| match definition.store.view(rule.left) {
        View::App { args: &[arg], .. } => Some(arg),
        _ => None,
    };
    let sort = |term| match definition.store.view(term) {
        View::Unknown { sort, .. } => Some(sort),
        _ => None,
    };
    sort(argument(no)?)?;
    sort(only_item(definition, argument(yes)?)?)
}
