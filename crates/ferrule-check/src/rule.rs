//! Checks a rewrite rule for every piece of code that fits it.
//!
//! The definition turns a rule into pairs of programs, one for each choice of types. In those a
//! hole is a call of an unknown function. So the pairs can be compared like any others, and a
//! counterexample says what the code in each hole does.

use crate::decide::equivalent;
use crate::pair::{Pair, Program, Verdict};
use ferrule_engine::{Engine, Interrupted};
use ferrule_symbolic::{GaveUp, Options, stopped};
use ferrule_term::{Store, TermId, View};
use std::collections::BTreeSet;
use std::time::Instant;

/// A rule that puts a piece of code in the place of another one.
pub struct Rule<'a> {
    /// The definition of the language.
    pub engine: &'a Engine,
    /// The store that has the rule. Terms of an answer go there as well.
    pub store: Store,
    /// A term that the definition can turn into a list of `ruleCase(…)`.
    pub term: TermId,
    /// How the question is answered.
    pub options: Options,
    /// The types that a difference is about, as a map.
    pub types: Option<TermId>,
    /// What the holes and the variables have in a difference, as a map.
    pub values: Option<TermId>,
    /// The simplification rules that the answer relies on without a proof.
    pub trusted: BTreeSet<String>,
}

impl<'a> Rule<'a> {
    /// Asks about the rule in this store.
    pub fn new(engine: &'a Engine, store: Store, term: TermId, options: Options) -> Rule<'a> {
        let trusted = BTreeSet::new();
        Rule { engine, store, term, options, types: None, values: None, trusted }
    }
}

/// Whether the new code can stand wherever the old code can.
pub fn check_rule(rule: &mut Rule, interrupted: Interrupted) -> Result<Verdict, GaveUp> {
    let start = Instant::now();
    let cases = cases(rule, interrupted)?;
    let time = rule.options.limits.time;
    let (mut unsure, mut refused, mut fits) = (None, String::new(), false);
    for [programs @ .., case] in cases {
        rule.options.limits.time = time.saturating_sub(start.elapsed());
        match check_case(rule, programs, interrupted) {
            Ok(Checked::Refused(why)) => refused = format!(": {why}"),
            Ok(Checked::Answered(Verdict::Same)) => fits = true,
            Ok(Checked::Answered(different)) => {
                rule.values = values(rule, programs, &different, interrupted);
                rule.types = Some(case);
                return Ok(different);
            }
            Err(why) if why.timed_out => return Err(why),
            // Other types can still have an input that settles it.
            Err(why) => {
                unsure = unsure.or(Some(why));
            }
        }
    }
    match unsure {
        Some(why) => Err(why),
        None if fits => Ok(Verdict::Same),
        None => Err(GaveUp::because(format!("the old code has no meaning for any type{refused}"))),
    }
}

enum Checked {
    Answered(Verdict),
    /// The language doesn't allow the old code for these types.
    Refused(String),
}

fn check_case(
    rule: &mut Rule,
    [before, after]: [TermId; 2],
    interrupted: Interrupted,
) -> Result<Checked, GaveUp> {
    let engine = rule.engine;
    let mut other = engine.definition().new_store();
    let [after] = other.import(&rule.store, [after]);
    let original = Program { engine, store: std::mem::take(&mut rule.store), term: before };
    let proposed = Program { engine, store: other, term: after };
    let mut pair = Pair::new(original, proposed, rule.options.clone());
    let mut answer = equivalent(&mut pair, interrupted);
    rule.store = pair.original.store;
    if let Ok(Verdict::Different(found)) = &mut answer
        && let Some(term) = &mut found.did[1].term
    {
        [*term] = rule.store.import(&pair.proposed.store, [*term]);
    }
    rule.trusted.extend(pair.trusted);
    match pair.refused {
        Some(why) => Ok(Checked::Refused(why)),
        None => answer.map(Checked::Answered),
    }
}

/// What an input means for the holes, in words that the definition has.
fn values(
    rule: &mut Rule,
    [before, after]: [TermId; 2],
    answer: &Verdict,
    interrupted: Interrupted,
) -> Option<TermId> {
    let Verdict::Different(found) = answer else { return None };
    let symbol = rule.engine.find("ruleInput")?;
    let term = rule.store.app(symbol, &[before, after, found.input, found.calls?]);
    rule.engine.evaluate(&mut rule.store, term, rule.options.limits, interrupted).ok()
}

/// The pairs of programs that a rule stands for, each with its types.
fn cases(rule: &mut Rule, interrupted: Interrupted) -> Result<Vec<[TermId; 3]>, GaveUp> {
    let Rule { engine, store, term, options, .. } = rule;
    let cases = engine.evaluate(store, *term, options.limits, interrupted);
    let cases = cases.map_err(|stop| stopped(stop, engine.definition(), store))?;
    if !matches!(store.view(cases), View::List { .. }) {
        let reason = engine.definition().print(store, cases).to_string();
        return Err(GaveUp::because(format!("this rule isn't supported: {reason}")));
    }
    let case = |case| <[TermId; 3]>::try_from(store.parts(case)).ok();
    Ok(store.parts(cases).into_iter().filter_map(case).collect())
}
