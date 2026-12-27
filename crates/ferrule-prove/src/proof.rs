//! Follows a program with unknown numbers until every path has come to where its claim says.

use crate::fit::differences;
use crate::numbers::Numbers;
use ferrule_engine::{Engine, Interrupted, Limit, Limits, SearchError, Stop, Unknowns};
use ferrule_kore::{Definition, Rule, RuleKind, readable};
use ferrule_smt::{Reason, Solver};
use ferrule_term::{Store, TermId, View};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How claims are proved. The limits are for each claim.
#[derive(Clone, Copy, Debug)]
pub struct Options<'a> {
    /// The Z3 to run.
    pub solver: &'a Path,
    /// `steps` is for the rules that are applied to one configuration.
    pub limits: Limits,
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

/// How much work Z3 may do for one condition, in its own measure.
const SOLVER_STEPS: u64 = 4_000_000;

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

/// A variable of a claim under a name that no other one has.
fn renamed(store: &mut Store, variable: TermId, end: &str) -> TermId {
    let View::Unknown { sort, name, width } = store.view(variable) else {
        unreachable!("only unknowns are replaced")
    };
    let View::String(name) = store.view(name) else { unreachable!("a name is a string") };
    let name = readable(name.strip_prefix("Var").unwrap_or(name)) + end;
    store.unknown(sort, &name, width)
}

/// A claim with variables of its own.
struct Instance {
    left: TermId,
    right: TermId,
    requires: TermId,
    ensures: TermId,
    /// Its variables.
    variables: HashSet<TermId>,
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

/// Whether a configuration is what one side of a claim describes.
enum Fit {
    /// It is, if the variables that aren't numbers stand for these terms.
    Always(HashMap<TermId, TermId>),
    /// It is for the values for which this holds.
    Sometimes(TermId),
    Never,
}

/// What Z3 says about a condition.
enum Truth {
    Always,
    NotAlways,
    Unknown,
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
        let mut store = Store::above(Arc::clone(&definition.store));
        let zero = store.small_int(0);
        let [ints, booleans] = [zero, TermId::TRUE].map(|term| definition.sort_of(&store, term));
        let memory = (options.limits.memory >> 20) as u64;
        Prover {
            engine,
            store,
            numbers: Numbers::new(ints, booleans),
            solver: Solver::new(options.solver, memory.max(1)),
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

    /// Goes to where a claim says that this configuration gets.
    fn use_claim(&mut self, configuration: TermId) -> Result<Option<State>, Halt> {
        let known = self.numbers.path.len();
        let mut sometimes = None;
        for index in 0..self.definition().claims.len() {
            let (instance, fit) = self.fit_claim(index, configuration)?;
            if let Fit::Always(bound) = &fit
                && let Some(state) = self.after_claim(&instance, bound)
            {
                self.used.insert(index);
                return Ok(Some(state));
            }
            if let Fit::Sometimes(condition) = fit {
                let path = self.numbers.path.clone();
                sometimes = sometimes.or(Some((condition, path)));
            }
            self.numbers.path.truncate(known);
        }
        if let Some((condition, path)) = sometimes {
            // The path says what the variables of that claim stand for.
            self.numbers.path = path;
            return Err(Halt::Depends(condition));
        }
        Ok(None)
    }

    /// Whether a configuration is where a claim starts.
    fn fit_claim(
        &mut self,
        index: usize,
        configuration: TermId,
    ) -> Result<(Instance, Fit), GaveUp> {
        let claim = &self.definition().claims[index];
        self.copies += 1;
        let instance = self.instance(claim, &format!("#{}", self.copies));
        let sides = [instance.left, instance.requires];
        let place = format!("{} is about this", name(claim));
        let fit = self.fit(sides, &instance.variables, configuration, &place)?;
        Ok((instance, fit))
    }

    /// Where a claim leads, if its variables stand for these terms.
    fn after_claim(&mut self, claim: &Instance, bound: &HashMap<TermId, TermId>) -> Option<State> {
        let configuration = self.put_in(claim.right, bound)?;
        let assume = Some(self.put_in(claim.ensures, bound)?);
        Some(State { configuration, path: self.numbers.path.clone(), assume, has_moved: true })
    }

    /// The claim with another name for each variable.
    fn instance(&mut self, claim: &Rule, end: &str) -> Instance {
        let mut variables = HashSet::new();
        let mut rename = |store: &mut Store, term| {
            let new = renamed(store, term, end);
            variables.insert(new);
            new
        };
        let sides = [claim.left, claim.right, claim.requires, claim.ensures];
        let [left, right, requires, ensures] = sides.map(|side| {
            let side = self.store.replace_unknowns(side, &mut rename);
            side.expect("different variables stay different")
        });
        Instance { left, right, requires, ensures, variables }
    }

    /// Finds values for the variables of a pattern so that it is this configuration, and proves that
    /// its condition holds then. Integers and Booleans aren't put into the pattern: from now on the
    /// path says what they are. The result says what the other variables stand for.
    fn fit(
        &mut self,
        [pattern, condition]: [TermId; 2],
        variables: &HashSet<TermId>,
        configuration: TermId,
        place: &str,
    ) -> Result<Fit, GaveUp> {
        let known = self.numbers.path.len();
        let found = self.try_to_fit([pattern, condition], variables, configuration, place);
        let found = match found {
            Err(Halt::Stuck(why)) if why.timed_out => return Err(why),
            // Nobody can say whether it fits, so this isn't the way to go on.
            Err(_) => Fit::Never,
            Ok(found) => found,
        };
        if matches!(found, Fit::Never) {
            self.numbers.path.truncate(known);
        }
        Ok(found)
    }

    fn try_to_fit(
        &mut self,
        [pattern, condition]: [TermId; 2],
        variables: &HashSet<TermId>,
        configuration: TermId,
        place: &str,
    ) -> Result<Fit, Halt> {
        let pattern = self.evaluate(pattern)?;
        let mut bound = HashMap::new();
        let Some(pairs) = self.pairs(pattern, variables, configuration, &mut bound) else {
            return Ok(Fit::Never);
        };
        let mut wanted = self.stand_for(&pairs, variables);
        let Some(condition) = self.put_in(condition, &bound) else { return Ok(Fit::Never) };
        wanted.push(self.evaluate(condition)?);
        if let Truth::Always = self.holds(&wanted)? {
            return Ok(Fit::Always(bound));
        }
        self.note_missing(&wanted, place)?;
        let all = self.numbers.all(&mut self.store, &wanted);
        let opposite = self.numbers.not(&mut self.store, all);
        Ok(match self.holds(&[opposite])? {
            Truth::Always => Fit::Never,
            Truth::NotAlways | Truth::Unknown => Fit::Sometimes(all),
        })
    }

    /// The numbers that have to be equal for a pattern to fit. What its other variables stand for
    /// goes into `bound`. None, if it doesn't fit.
    fn pairs(
        &self,
        pattern: TermId,
        variables: &HashSet<TermId>,
        configuration: TermId,
        bound: &mut HashMap<TermId, TermId>,
    ) -> Option<Vec<(TermId, TermId)>> {
        let (store, numbers, definition) = (&self.store, &self.numbers, self.definition());
        let mut bind = |variable, term| {
            let is_open = variables.contains(&variable) && numbers.sort(store, variable).is_none();
            let [sort, wanted] = [term, variable].map(|term| definition.sort_of(store, term));
            let fits = is_open && definition.is_subsort(sort, wanted);
            fits && *bound.entry(variable).or_insert(term) == term
        };
        differences(store, numbers, pattern, configuration, &mut bind).ok()
    }

    /// Lets each variable stand for the first value that it meets. The result is what else has to
    /// be equal.
    fn stand_for(
        &mut self,
        pairs: &[(TermId, TermId)],
        variables: &HashSet<TermId>,
    ) -> Vec<TermId> {
        let mut wanted = Vec::new();
        let mut has_value = HashSet::new();
        for &(variable, value) in pairs {
            let equal = self.numbers.equal(&mut self.store, variable, value);
            let is_new = variables.contains(&variable) && has_value.insert(variable);
            if is_new { &mut self.numbers.path } else { &mut wanted }.push(equal);
        }
        wanted
    }

    /// Remembers the first of these conditions that isn't sure to hold.
    fn note_missing(&mut self, wanted: &[TermId], place: &str) -> Result<(), GaveUp> {
        for &condition in wanted {
            let why = match self.holds(&[condition])? {
                Truth::Always => continue,
                Truth::NotAlways => "this can be wrong",
                Truth::Unknown => "Z3 doesn't know whether this holds",
            };
            let condition = self.numbers.show(&self.store, condition);
            self.missing.get_or_insert(format!("{place}, but {why}: {condition}"));
        }
        Ok(())
    }

    /// Puts terms in the place of variables. Nothing, if two items of a set become the same.
    fn put_in(&mut self, term: TermId, bound: &HashMap<TermId, TermId>) -> Option<TermId> {
        let mut new = |_: &mut Store, term| bound.get(&term).copied().unwrap_or(term);
        self.store.replace_unknowns(term, &mut new)
    }

    /// Computes the functions in a term.
    fn evaluate(&mut self, term: TermId) -> Result<TermId, Halt> {
        loop {
            let limits = self.limits()?;
            let found = self.engine.evaluate_unknown(
                &mut self.store,
                term,
                limits,
                &mut *self.interrupted,
                &mut self.numbers,
            );
            match found {
                Ok(found) => return Ok(found),
                Err(stop) => self.settle(stop)?,
            }
        }
    }

    /// Finds out what a computation has stopped for, if the path decides that.
    fn settle(&mut self, stop: Stop) -> Result<(), Halt> {
        let condition = match stop {
            Stop::Limit(Limit::Time) => return Err(GaveUp::time().into()),
            Stop::Unknown(term)
                if self.numbers.sort(&self.store, term) == Some(self.numbers.booleans)
                    && self.numbers.decide(&self.store, term).is_none() =>
            {
                term
            }
            stop => return Err(GaveUp::because(self.explain_stop(stop)).into()),
        };
        let opposite = self.numbers.not(&mut self.store, condition);
        for fact in [condition, opposite] {
            if let Truth::Always = self.holds(&[fact])? {
                self.numbers.path.push(fact);
                return Ok(());
            }
        }
        Err(Halt::Depends(condition))
    }

    /// Whether all of these hold for every input that takes this path.
    fn holds(&mut self, conditions: &[TermId]) -> Result<Truth, GaveUp> {
        let path = &self.numbers.path;
        if conditions.iter().all(|term| *term == TermId::TRUE || path.contains(term)) {
            return Ok(Truth::Always);
        }
        let question = self.numbers.question(&self.store, path, conditions);
        let time = self.time_left();
        let answer = self.solver.ask(&question, SOLVER_STEPS, time, &mut *self.interrupted);
        match answer {
            Ok(ferrule_smt::Answer::Never) => Ok(Truth::Always),
            Ok(ferrule_smt::Answer::Sometimes(_)) => Ok(Truth::NotAlways),
            Ok(ferrule_smt::Answer::Unknown(Reason::Time)) => Err(GaveUp::time()),
            Ok(ferrule_smt::Answer::Unknown(_)) => Ok(Truth::Unknown),
            Err(error) => {
                let reason = format!("Z3 can't be asked: {error}");
                // Without Z3, nothing else that is said about this configuration helps.
                self.missing = Some(reason.clone());
                Err(GaveUp::because(reason))
            }
        }
    }

    fn time_left(&self) -> Duration {
        self.deadline.map_or(Duration::MAX, |end| end.saturating_duration_since(Instant::now()))
    }

    fn limits(&self) -> Result<Limits, GaveUp> {
        let time = self.time_left();
        if time.is_zero() { Err(GaveUp::time()) } else { Ok(Limits { time, ..self.limits }) }
    }

    fn shown(&self, term: TermId) -> String {
        self.numbers.show(&self.store, term)
    }

    /// The term with what each unknown stands for, in K's words.
    fn readable(&mut self, term: TermId) -> TermId {
        let numbers = &self.numbers;
        let mut new = |store: &mut Store, term| match (numbers.sort(store, term), store.view(term))
        {
            (Some(sort), View::Unknown { .. }) => {
                let text = numbers.show(store, term);
                store.unknown(sort, &text, 0)
            }
            _ => term,
        };
        self.store.replace_unknowns(term, &mut new).unwrap_or(term)
    }

    fn explain_stop(&mut self, stop: Stop) -> String {
        let stop = match stop {
            Stop::Unknown(term) => Stop::Unknown(self.readable(term)),
            Stop::Undefined(term) => Stop::Undefined(self.readable(term)),
            stop => stop,
        };
        stop.explain(self.definition(), &self.store).to_string()
    }

    /// Says where it happened, and what was missing there.
    fn explain(&mut self, state: &State, why: GaveUp) -> GaveUp {
        let configuration = Some(self.readable(state.configuration));
        let conditions = state.path.iter().map(|&condition| self.shown(condition)).collect();
        let missing = self.missing.take().filter(|_| !why.timed_out);
        GaveUp { configuration, conditions, reason: missing.unwrap_or(why.reason), ..why }
    }
}
