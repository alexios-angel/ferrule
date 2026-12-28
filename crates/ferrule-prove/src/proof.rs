//! Follows a program with unknown numbers until every path has come to where its claim says.

mod ask;
mod claims;
mod fit;

use crate::differences::Sorts;
use crate::numbers::Numbers;
use ask::Truth;
use claims::Instance;
use ferrule_engine::{Engine, Interrupted, Limits, SearchError};
use ferrule_kore::{Definition, Rule, RuleKind};
use ferrule_smt::Solver;
use ferrule_term::{Store, TermId};
use fit::Fit;
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::time::Instant;

/// How claims are proved. The limits are for each claim.
#[derive(Clone, Debug)]
pub struct Options {
    /// The Z3 to run.
    pub solver: PathBuf,
    /// `steps` is for the rules that are applied to one configuration.
    pub limits: Limits,
}

impl Default for Options {
    fn default() -> Options {
        Options { solver: ferrule_smt::z3(), limits: Limits::default() }
    }
}

/// What came of one claim.
#[derive(Clone, Debug)]
pub struct Proof {
    /// Its number in the definition.
    pub claim: usize,
    /// The answer.
    pub answer: Answer,
}

/// Whether a claim holds.
#[derive(Clone, Debug)]
pub enum Answer {
    /// It does, if these claims do, which their author vouches for.
    Proved {
        /// The numbers of the claims.
        trusted: Vec<usize>,
    },
    /// Its author vouches for it, so nobody has looked.
    Trusted,
    /// Nobody knows. The claim can be right all the same.
    GaveUp(GaveUp),
}

/// Why there is no proof.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct GaveUp {
    /// The reason in words.
    pub reason: String,
    /// Whether it was the clock, so that another try can end in another way.
    pub timed_out: bool,
    /// The configuration in which it happened.
    pub configuration: Option<TermId>,
    /// What holds on the way there.
    pub conditions: Vec<String>,
}

impl GaveUp {
    fn because(reason: impl Into<String>) -> GaveUp {
        GaveUp {
            reason: reason.into(),
            timed_out: false,
            configuration: None,
            conditions: Vec::new(),
        }
    }

    fn time() -> GaveUp {
        GaveUp { timed_out: true, ..GaveUp::because("the limit on time was reached") }
    }
}

/// How many configurations are looked at for one claim. A loop without a claim of its own would go
/// on for ever.
const MOST_STATES: usize = 10_000;

/// How often it is followed what happens if a condition holds, and what if it doesn't.
const MOST_CASES: usize = 200;

/// Tries to prove every claim of a definition. The store has the terms of the answers.
pub fn prove(engine: &Engine, options: Options, interrupted: Interrupted) -> (Store, Vec<Proof>) {
    let mut prover = Prover::new(engine, options, interrupted);
    let claims = &engine.definition().claims;
    let mut used = Vec::new();
    let mut proofs = Vec::new();
    for (claim, rule) in claims.iter().enumerate() {
        let answer = if rule.trusted {
            Answer::Trusted
        } else {
            match prover.prove(rule) {
                Ok(()) => Answer::Proved { trusted: Vec::new() },
                Err(why) => Answer::GaveUp(why),
            }
        };
        used.push(std::mem::take(&mut prover.used));
        proofs.push(Proof { claim, answer });
    }
    rely(claims, &used, &mut proofs);
    (prover.store, proofs)
}

/// A proof is worth nothing if it uses a claim that has none.
fn rely(claims: &[Rule], used: &[BTreeSet<usize>], proofs: &mut [Proof]) {
    let has_failed = |proof: &Proof| matches!(proof.answer, Answer::GaveUp(_));
    while let Some((claim, missing)) = proofs.iter().find_map(|proof| {
        let missing = used[proof.claim].iter().find(|&&other| has_failed(&proofs[other]))?;
        (!has_failed(proof)).then_some((proof.claim, *missing))
    }) {
        let reason = format!("it needs {}, which isn't proved", name(&claims[missing]));
        proofs[claim].answer = Answer::GaveUp(GaveUp::because(reason));
    }
    for (claim, proof) in proofs.iter_mut().enumerate() {
        // A proof also stands on what the claims that it uses stand on.
        let mut all = BTreeSet::from([claim]);
        let mut open = vec![claim];
        while let Some(next) = open.pop() {
            open.extend(used[next].iter().filter(|&&other| all.insert(other)));
        }
        if let Answer::Proved { trusted } = &mut proof.answer {
            trusted.extend(all.into_iter().filter(|&other| claims[other].trusted));
        }
    }
}

/// What a message calls a claim.
fn name(claim: &Rule) -> String {
    match &claim.label {
        Some(label) => format!("the claim '{label}'"),
        None => format!("the claim in line {}", claim.origin.line),
    }
}

/// A configuration on the way.
#[derive(Clone)]
struct State {
    configuration: TermId,
    /// What is known about the unknown values.
    path: Vec<TermId>,
    /// What is known as well, but isn't computed yet, no more than the configuration is.
    assume: Option<TermId>,
    /// Whether the program has made a step. Only then may a claim be used for its own proof, or
    /// every claim would prove itself.
    has_moved: bool,
}

/// What has been looked at for one claim.
#[derive(Default)]
struct Way {
    /// The configurations with what is known there.
    seen: HashSet<(TermId, Vec<TermId>)>,
    /// How often there were two cases.
    cases: usize,
}

/// Why it can't go on like this.
enum Halt {
    /// It depends on this Boolean. Both ways have to be followed.
    Depends(TermId),
    Stuck(GaveUp),
}

impl From<GaveUp> for Halt {
    fn from(why: GaveUp) -> Halt {
        Halt::Stuck(why)
    }
}

struct Prover<'e, 'i> {
    engine: &'e Engine,
    store: Store,
    numbers: Numbers,
    solver: Solver,
    limits: Limits,
    deadline: Option<Instant>,
    interrupted: Interrupted<'i>,
    /// How often a claim was used.
    copies: usize,
    /// The claims that the current proof uses.
    used: BTreeSet<usize>,
    /// What was missing for the current configuration to be the end, or to fit a claim.
    missing: Option<String>,
}

impl<'e, 'i> Prover<'e, 'i> {
    fn new(engine: &'e Engine, options: Options, interrupted: Interrupted<'i>) -> Prover<'e, 'i> {
        let definition = engine.definition();
        let mut store = definition.new_store();
        let zero = store.small_int(0);
        let [ints, booleans] = [zero, TermId::TRUE].map(|term| definition.sort_of(&store, term));
        let memory = (options.limits.memory >> 20) as u64;
        Prover {
            engine,
            store,
            numbers: Numbers::new(Sorts { ints, booleans }),
            solver: Solver::new(&options.solver, memory.max(1)),
            limits: options.limits,
            deadline: None,
            interrupted,
            copies: 0,
            used: BTreeSet::new(),
            missing: None,
        }
    }

    fn definition(&self) -> &'e Definition {
        self.engine.definition()
    }

    fn prove(&mut self, claim: &Rule) -> Result<(), GaveUp> {
        self.refuse_simplifications()?;
        self.deadline = Instant::now().checked_add(self.limits.time);
        let goal = self.instance(claim, "");
        let mut open = vec![State {
            configuration: goal.left,
            path: Vec::new(),
            assume: Some(goal.requires),
            has_moved: false,
        }];
        let mut way = Way::default();
        while let Some(state) = open.pop() {
            open.extend(self.follow(state, &goal, &mut way)?);
        }
        Ok(())
    }

    fn refuse_simplifications(&self) -> Result<(), GaveUp> {
        let mut rules = self.definition().rules.iter();
        let Some(rule) = rules.find(|rule| rule.kind == RuleKind::Simplification) else {
            return Ok(());
        };
        let (file, line) = (&rule.origin.file, rule.origin.line);
        let what = "simplification rules aren't supported in a proof of a claim";
        Err(GaveUp::because(format!("{file}:{line}: {what}")))
    }

    /// The states that are still to be looked at after this one.
    fn follow(
        &mut self,
        mut state: State,
        goal: &Instance,
        way: &mut Way,
    ) -> Result<Vec<State>, GaveUp> {
        if way.seen.len() == MOST_STATES {
            let reason = format!("there is no end after {MOST_STATES} configurations");
            return Err(self.explain(&state, GaveUp::because(reason)));
        }
        self.numbers.path.clone_from(&state.path);
        self.missing = None;
        let next = self.next(&mut state, goal, &mut way.seen);
        state.path.clone_from(&self.numbers.path);
        match next {
            Ok(next) => Ok(next),
            Err(Halt::Depends(_)) if way.cases == MOST_CASES => {
                let reason = format!("there are more than {MOST_CASES} cases");
                Err(self.explain(&state, GaveUp::because(reason)))
            }
            Err(Halt::Depends(condition)) => {
                way.cases += 1;
                let opposite = self.numbers.not(&mut self.store, condition);
                let case = |condition| {
                    let mut state = state.clone();
                    state.path.push(condition);
                    state
                };
                Ok([opposite, condition].map(case).into())
            }
            // Nobody has to get here if nobody can.
            Err(Halt::Stuck(why))
                if !why.timed_out && matches!(self.holds(&[TermId::FALSE])?, Truth::Always) =>
            {
                Ok(Vec::new())
            }
            Err(Halt::Stuck(why)) => Err(self.explain(&state, why)),
        }
    }

    /// Where a state goes from here. Nowhere, if it is where the claim says.
    fn next(
        &mut self,
        state: &mut State,
        goal: &Instance,
        seen: &mut HashSet<(TermId, Vec<TermId>)>,
    ) -> Result<Vec<State>, Halt> {
        if let Some(condition) = state.assume {
            state.configuration = self.evaluate(state.configuration)?;
            let condition = self.evaluate(condition)?;
            state.assume = None;
            if condition != TermId::TRUE {
                self.numbers.path.push(condition);
            }
        }
        let configuration = state.configuration;
        if !seen.insert((configuration, self.numbers.path.clone())) {
            return Ok(Vec::new());
        }
        let is_open = |&&variable: &&TermId| self.shown(variable).starts_with('?');
        let open: HashSet<TermId> = goal.variables.iter().filter(is_open).copied().collect();
        let place = "it gets to where the claim says";
        let known = self.numbers.path.len();
        if let Fit::Always(_) = self.fit([goal.right, goal.ensures], &open, configuration, place)? {
            return Ok(Vec::new());
        }
        // This isn't the end yet. So the variables of the claim don't stand for anything so far.
        self.numbers.path.truncate(known);
        if state.has_moved
            && let Some(next) = self.use_claim(configuration)?
        {
            return Ok(vec![next]);
        }
        let found = self.successors(configuration)?;
        if found.is_empty() {
            return Err(
                GaveUp::because("no rule fits before it gets to where the claim says").into()
            );
        }
        let path = &self.numbers.path;
        let state = |configuration| State {
            configuration,
            path: path.clone(),
            assume: None,
            has_moved: true,
        };
        Ok(found.into_iter().map(state).collect())
    }

    /// Where every rule that fits leads.
    fn successors(&mut self, configuration: TermId) -> Result<Vec<TermId>, Halt> {
        loop {
            let limits = self.limits()?;
            let found = self.engine.successors(
                &mut self.store,
                configuration,
                limits,
                &mut *self.interrupted,
                &mut self.numbers,
            );
            match found {
                Ok(found) => return Ok(found),
                Err(SearchError::Stop(stop)) => self.settle(stop)?,
                Err(SearchError::Refusal(refusal)) => {
                    return Err(GaveUp::because(refusal.to_string()).into());
                }
            }
        }
    }
}
