//! Simplification rules of a definition, for operations on unknown values.
//!
//! A rule is matched with how a value was computed. Each rule that was used has to be proved before
//! the question gets an answer, once for each kind of argument, unless its author vouches for it.

use crate::hooks::{Context, handle};
use crate::memory::Aliasing;
use crate::question::{GaveUp, Possible, Question};
use crate::value::ValueId;
use ferrule_builtins::{Builtin, Call, Outcome, Problem};
use ferrule_kore::{Definition, RuleKind};
use ferrule_term::{SortId, Store, TermId, View};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

/// The groups of operations that a rule can be about.
const GROUPS: [&str; 4] = ["BITS", "BOOL", "INT", "KEQUAL"];

/// So many rules can be applied one inside another. After that a value stays as it is, because two
/// rules could turn it back and forth.
const MOST_NESTED: u32 = 32;

/// A value can be computed in several ways, and this many of them are kept.
const MOST_WAYS: usize = 8;

/// One side of a rule, or its condition.
enum Side {
    /// A variable or a known value.
    Leaf(TermId),
    Call(&'static Builtin, SortId, Vec<Side>),
}

struct Rule {
    left: Side,
    right: Side,
    requires: Side,
    /// The variables, by whether they have to be known.
    wanted: Vec<(TermId, bool)>,
    trusted: bool,
    /// The file and the line.
    place: String,
    priority: u32,
}

/// What the variables of a rule stand for.
type Bindings = BTreeMap<TermId, TermId>;

/// An operation and its arguments.
type Way = (&'static str, Box<[TermId]>);

/// The rules, and what was done with them for one question.
#[derive(Default)]
pub struct Rules {
    list: Arc<[Rule]>,
    /// How the unknown values were computed.
    ways: HashMap<TermId, Vec<Way>>,
    /// How many rules are being applied at the moment, one inside another.
    nested: u32,
    /// The rules that were used, with an example of what the variables stood for. The key says
    /// which of those values were known, and how wide the others are.
    used: BTreeMap<(usize, Vec<String>), Bindings>,
    trusted: BTreeSet<usize>,
}

impl Side {
    fn new(definition: &Definition, term: TermId) -> Result<Side, String> {
        let View::App { symbol, args } = definition.store.view(term) else {
            return Ok(Side::Leaf(term));
        };
        let symbol = definition.symbol(symbol);
        let hook = symbol.hook.as_deref().unwrap_or_default();
        let group = hook.split('.').next().unwrap_or_default();
        let builtin = ferrule_builtins::find(hook).filter(|_| GROUPS.contains(&group));
        let builtin = builtin.ok_or_else(|| {
            format!("it uses {}, and not only built-in operations on numbers", symbol.name)
        })?;
        let args = args.iter().map(|&arg| Side::new(definition, arg)).collect::<Result<_, _>>()?;
        Ok(Side::Call(builtin, symbol.result, args))
    }

    fn variables(&self, store: &Store, found: &mut Vec<TermId>) {
        match self {
            Side::Leaf(term) if matches!(store.view(*term), View::Unknown { .. }) => {
                found.push(*term);
            }
            Side::Leaf(_) => {}
            Side::Call(_, _, args) => args.iter().for_each(|arg| arg.variables(store, found)),
        }
    }
}

impl Rule {
    fn new(definition: &Definition, rule: &ferrule_kore::Rule) -> Result<Rule, String> {
        let side = |term| Side::new(definition, term);
        let left = side(rule.left)?;
        let mut variables = Vec::new();
        left.variables(&definition.store, &mut variables);
        let mut wanted = Vec::new();
        for (names, known) in [(&rule.concrete, true), (&rule.symbolic, false)] {
            let Some(names) = names else { continue };
            let names = if names.is_empty() { &variables } else { names };
            wanted.extend(names.iter().map(|&name| (name, known)));
        }
        Ok(Rule {
            left,
            right: side(rule.right)?,
            requires: side(rule.requires)?,
            wanted,
            trusted: rule.trusted,
            place: format!("{}:{}", rule.origin.file, rule.origin.line),
            priority: rule.priority,
        })
    }
}

impl Rules {
    /// Collects the simplification rules of a definition.
    pub fn new(definition: &Definition) -> Result<Rules, GaveUp> {
        let mut rules = Vec::new();
        for rule in definition.rules.iter().filter(|rule| rule.kind == RuleKind::Simplification) {
            rules.push(Rule::new(definition, rule).map_err(|why| {
                let place = format!("{}:{}", rule.origin.file, rule.origin.line);
                GaveUp::because(format!(
                    "the simplification rule at {place} isn't supported: {why}"
                ))
            })?);
        }
        rules.sort_by_key(|rule| rule.priority);
        Ok(Rules { list: rules.into(), ..Rules::default() })
    }

    /// The rules that were used without a proof, because their author vouches for them.
    pub fn trusted(&self) -> Vec<String> {
        self.trusted.iter().map(|&rule| self.list[rule].place.clone()).collect()
    }

    fn remember(&mut self, result: TermId, hook: &'static str, args: &[TermId]) {
        let ways = self.ways.entry(result).or_default();
        let is_new = ways.iter().all(|(own, others)| (*own, &**others) != (hook, args));
        if is_new && ways.len() < MOST_WAYS {
            ways.push((hook, args.into()));
        }
    }

    /// Finds what the variables have to stand for. `None` if the side can't be this term.
    fn fits(&self, store: &Store, side: &Side, term: TermId, bound: &Bindings) -> Option<Bindings> {
        match side {
            Side::Leaf(leaf) if matches!(store.view(*leaf), View::Unknown { .. }) => {
                let mut bound = bound.clone();
                (*bound.entry(*leaf).or_insert(term) == term).then_some(bound)
            }
            Side::Leaf(leaf) => (*leaf == term).then(|| bound.clone()),
            Side::Call(builtin, _, sides) => {
                let mut ways = self.ways.get(&term)?.iter();
                ways.find_map(|(hook, args)| {
                    let same = *hook == builtin.hook;
                    same.then(|| self.all_fit(store, sides, args, bound)).flatten()
                })
            }
        }
    }

    fn all_fit(
        &self,
        store: &Store,
        sides: &[Side],
        terms: &[TermId],
        bound: &Bindings,
    ) -> Option<Bindings> {
        let mut pairs = sides.iter().zip(terms);
        pairs.try_fold(bound.clone(), |bound, (side, &term)| self.fits(store, side, term, &bound))
    }

    /// The bindings with which a rule fits a call.
    fn fits_call(&self, rule: &Rule, hook: &str, call: &Call) -> Option<Bindings> {
        let Side::Call(builtin, _, sides) = &rule.left else { return None };
        if builtin.hook != hook {
            return None;
        }
        let bound = self.all_fit(call.store, sides, call.args, &Bindings::new())?;
        let is_known = |name| !call.store.has_unknowns(bound[&name]);
        rule.wanted.iter().all(|&(name, known)| is_known(name) == known).then_some(bound)
    }
}

impl Context {
    /// Computes an operation, with the help of the rules.
    pub fn compute_with_rules(&mut self, hook: &'static str, call: &mut Call) -> Outcome {
        if self.rules.list.is_empty() {
            return self.compute(hook, call);
        }
        if self.rules.nested < MOST_NESTED {
            let list = Arc::clone(&self.rules.list);
            self.rules.nested += 1;
            let mut rules = list.iter().enumerate();
            let result = rules.find_map(|(index, rule)| self.apply_rule(index, rule, hook, call));
            self.rules.nested -= 1;
            if let Some(result) = result {
                return Ok(result);
            }
        }
        let result = self.compute(hook, call)?;
        if handle(call.store, result).is_some() {
            self.rules.remember(result, hook, call.args);
        }
        Ok(result)
    }

    fn apply_rule(
        &mut self,
        index: usize,
        rule: &Rule,
        hook: &'static str,
        call: &mut Call,
    ) -> Option<TermId> {
        let bound = self.rules.fits_call(rule, hook, call)?;
        if self.work_out(call.store, &rule.requires, &bound).ok()? != TermId::TRUE {
            return None;
        }
        let result = self.work_out(call.store, &rule.right, &bound).ok()?;
        if rule.trusted {
            self.rules.trusted.insert(index);
        } else {
            let kinds = bound.values().map(|&term| self.kind(call.store, term)).collect();
            self.rules.used.entry((index, kinds)).or_insert(bound);
        }
        Some(result)
    }

    /// What a proof for a term is good for: a known value stands for itself, and an unknown one for
    /// every value of its width.
    fn kind(&self, store: &Store, term: TermId) -> String {
        match handle(store, term) {
            Some((letter, value)) => format!("{letter}{}", self.values.width(ValueId(value))),
            None => format!("known {}", term.0),
        }
    }

    /// The value of a side, or of a condition. One that is decided in this run is `true` or `false`.
    fn work_out(&mut self, store: &mut Store, side: &Side, bound: &Bindings) -> Outcome {
        let (builtin, sort, sides) = match side {
            Side::Leaf(leaf) => return Ok(bound.get(leaf).copied().unwrap_or(*leaf)),
            Side::Call(builtin, sort, sides) => (*builtin, *sort, sides),
        };
        let args = sides.iter().map(|side| self.work_out(store, side, bound));
        let args = args.collect::<Result<Vec<_>, _>>()?;
        let mut call = Call { store, args: &args, sort, width: 0, names: &[] };
        let result = match (builtin.run)(&mut call) {
            Err(Problem::Unknown) => self.compute_with_rules(builtin.hook, &mut call)?,
            result => result?,
        };
        let decided = match handle(store, result) {
            Some(('b', value)) => self.aliasing.decided(&self.values, ValueId(value)),
            _ => None,
        };
        Ok(decided.map_or(result, TermId::from_bool))
    }
}

/// Proofs.
impl Question<'_> {
    /// Proves every rule that was used and that nobody vouches for.
    pub fn prove_rules(&mut self, store: &mut Store) -> Result<(), GaveUp> {
        // Without the rules, so that none is used to prove itself.
        let rules = std::mem::take(&mut self.context.rules);
        for (&(index, _), bound) in &rules.used {
            let rule = &rules.list[index];
            let bound = self.any_like(store, bound);
            self.prove(store, rule, &bound).map_err(|why| GaveUp {
                reason: format!(
                    "the simplification rule at {} was used: {}",
                    rule.place, why.reason
                ),
                ..why
            })?;
        }
        self.context.rules = rules;
        Ok(())
    }

    /// The same bindings with a new unknown value in the place of each one that isn't known.
    fn any_like(&mut self, store: &mut Store, bound: &Bindings) -> Bindings {
        let mut like = Bindings::new();
        for (&name, &term) in bound {
            let new = match (handle(store, term), store.view(term)) {
                (Some((letter, value)), View::Unknown { sort, .. }) => {
                    let values = &mut self.context.values;
                    let width = values.width(ValueId(value));
                    let value = values.input(&format!("rule{}", like.len()), width);
                    match letter {
                        'b' => self.context.bool_term(store, sort, value),
                        'i' => self.context.int_term(store, sort, value),
                        _ => self.context.bits_term(store, sort, value),
                    }
                }
                _ => term,
            };
            like.insert(name, new);
        }
        like
    }

    fn prove(&mut self, store: &mut Store, rule: &Rule, bound: &Bindings) -> Result<(), GaveUp> {
        self.context.aliasing = Aliasing::default();
        let undefined = |_| GaveUp::because("one of its sides may have no value");
        let requires = self.context.work_out(store, &rule.requires, bound).map_err(undefined)?;
        let requires = self.context.value(store, requires).map_err(undefined)?;
        let mut state = crate::state::State::new(TermId::TRUE, Vec::new());
        state.assume(&mut self.context.values, requires);
        self.context.aliasing.facts = state.facts;
        let left = self.context.work_out(store, &rule.left, bound).map_err(undefined)?;
        let right = self.context.work_out(store, &rule.right, bound).map_err(undefined)?;
        let same = self.context.same(store, left, right).map_err(undefined)?;
        let differ = self.context.values.not(same);
        match self.possible(&[requires, differ], &[]) {
            Possible::No => Ok(()),
            Possible::Yes(_) => Err(GaveUp::because("its two sides aren't always equal")),
            Possible::Maybe(why) => Err(why),
        }
    }
}
