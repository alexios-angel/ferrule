//! Decides whether two programs do the same: first with some inputs, and then for all of them.

use crate::access::{new_accesses, touches_null};
use crate::compare::{Comparison, Problem, Seen, Suspect, What, observe};
use crate::loops::{Found, Match, Part};
use crate::trace;
use ferrule_engine::{Engine, Interrupted};
use ferrule_symbolic::{
    End, Frame, GaveUp, Obstacle, Options, Possible, Question, Rules, Side, State, ValueId,
};
use ferrule_term::{Store, TermId};

/// So many concrete inputs are tried before anything else.
const FIRST_TRIES: usize = 4;

/// A run on a concrete input is given up after so many rules, because a loop can take billions of
/// rounds.
const TRY_STEPS: u64 = 200_000;

/// A program and the definition of its language.
pub struct Program<'a> {
    /// The definition.
    pub engine: &'a Engine,
    /// The store that has the program. Terms of an answer go there as well.
    pub store: Store,
    /// The program.
    pub term: TermId,
}

/// What the caller vouches for. An answer can be wrong if it isn't true.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Facts {
    /// No pointer from outside points into the function's own stack frame, and a called function
    /// uses the frame only if it gets an address in it.
    pub private_frame: bool,
    /// Nothing can be read or written at the address 0.
    pub null_unmapped: bool,
}

/// Two programs, of which the second one should mean the same as the first one.
pub struct Pair<'a> {
    /// The program that is right.
    pub original: Program<'a>,
    /// The one that is checked.
    pub proposed: Program<'a>,
    /// What may be relied on.
    pub facts: Facts,
    /// Where the programs meet in their loops. A wrong hint costs at most the answer.
    pub matching: Vec<Match>,
    /// How the question is answered.
    pub options: Options<'a>,
    /// The simplification rules that the last answer relies on without a proof, by file and line.
    pub trusted: Vec<String>,
    /// Why the language doesn't allow the original, if it turned out not to.
    pub refused: Option<String>,
}

/// An input for which two programs differ. Both were run on it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Difference {
    /// The input, in the store of the original.
    pub input: TermId,
    /// The first thing that is different.
    pub what: What,
    /// What each program did there, the original first.
    pub did: [Did; 2],
    /// Where it did that, as its source says: an address or a line.
    pub at: [Option<i64>; 2],
    /// The calls of the original, as a list.
    pub calls: Option<TermId>,
}

/// What a program did, in words, and the term that says it exactly. The term is in the store of the
/// program.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Did {
    /// Such as "ends with".
    pub words: String,
    /// What the words are about.
    pub term: Option<TermId>,
}

/// The answer to whether two programs mean the same.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// They do, for every input.
    Same,
    /// They don't.
    Different(Box<Difference>),
}

/// Two runs that start with the same input.
#[derive(Clone)]
pub(crate) struct Joint {
    pub(crate) original: State,
    /// Its path has the conditions of both runs.
    pub(crate) proposed: State,
}

/// What it takes to compare the two programs of a pair.
pub(crate) struct Check<'q, 'i, 'a> {
    pub(crate) question: &'q mut Question<'i>,
    pub(crate) sides: [Side<'a>; 2],
    /// The simplification rules of each side, except for those of the side that is worked on.
    rules: [Rules; 2],
    programs: [TermId; 2],
    arguments: Vec<ValueId>,
    pub(crate) frames: Vec<Frame>,
    facts: Facts,
    refused: Option<String>,
    /// The conditions on the way through the last part of the original.
    pub(crate) conditions: Vec<ValueId>,
}

/// Whether the proposed program does the same as the original for every input for which the
/// original is defined.
pub fn equivalent(pair: &mut Pair, interrupted: Interrupted) -> Result<Verdict, GaveUp> {
    let mut question = Question::new(&pair.options, Rules::default(), interrupted);
    let Pair { original, proposed, facts, matching, .. } = pair;
    let rules = |program: &Program| Rules::new(program.engine.definition()).map_err(GaveUp::because);
    let rules = [rules(original)?, rules(proposed)?];
    let take = |program: &mut Program<'_>| std::mem::take(&mut program.store);
    let sides = [
        Side { engine: original.engine, store: take(original) },
        Side { engine: proposed.engine, store: take(proposed) },
    ];
    let mut check = Check {
        question: &mut question,
        sides,
        rules,
        programs: [original.term, proposed.term],
        arguments: Vec::new(),
        frames: Vec::new(),
        facts: *facts,
        refused: None,
        conditions: Vec::new(),
    };
    let answer = check.decide(matching).and_then(|answer| {
        // Rules only say something about unknown values, so a difference doesn't need them.
        if answer == Verdict::Same {
            check.prove_rules()?;
        }
        Ok(answer)
    });
    pair.refused = check.refused;
    pair.trusted = check.rules.iter().flat_map(Rules::trusted).collect();
    [original.store, proposed.store] = check.sides.map(|side| side.store);
    answer
}

impl Check<'_, '_, '_> {
    /// Does something with one of the programs, which needs the rules of its own language.
    pub(crate) fn on<T>(
        &mut self,
        number: usize,
        work: impl FnOnce(&mut Question, &mut Side) -> Result<T, GaveUp>,
    ) -> Result<T, GaveUp> {
        std::mem::swap(&mut self.question.context.rules, &mut self.rules[number]);
        let result = work(self.question, &mut self.sides[number]);
        std::mem::swap(&mut self.question.context.rules, &mut self.rules[number]);
        result
    }

    fn prove_rules(&mut self) -> Result<(), GaveUp> {
        self.on(0, |question, side| question.prove_rules(&mut side.store))?;
        self.on(1, |question, side| question.prove_rules(&mut side.store))
    }

    fn decide(&mut self, hints: &[Match]) -> Result<Verdict, GaveUp> {
        let [original, proposed] = self.prepare()?;
        for index in 0..FIRST_TRIES {
            if let Some(difference) = self.try_first(index)? {
                return Ok(Verdict::Different(difference));
            }
        }
        let start = Joint { original, proposed };
        match self.prove(start.clone(), hints) {
            Err(why) if !why.timed_out => self.search(why, start, hints),
            answer => answer,
        }
    }

    /// The first configurations.
    fn prepare(&mut self) -> Result<[State; 2], GaveUp> {
        let [a, b] = &mut self.sides;
        let [first, second] = self.programs;
        self.arguments = self.question.arguments(&mut [(&mut *a, first), (&mut *b, second)])?;
        for (side, program) in [(&mut *a, first), (&mut *b, second)] {
            self.frames.extend(self.question.frame(side, program)?);
        }
        self.frames.dedup();
        if self.facts.private_frame {
            self.question.context.aliasing.private = self.frames.first().copied();
        }
        let arguments = self.arguments.clone();
        Ok([
            self.on(0, |question, side| question.start(side, first, &arguments))?,
            self.on(1, |question, side| question.start(side, second, &arguments))?,
        ])
    }

    /// When there is no proof, more concrete inputs may still show a difference. So may the first
    /// rounds of a loop.
    fn search(&mut self, why: GaveUp, start: Joint, hints: &[Match]) -> Result<Verdict, GaveUp> {
        for index in FIRST_TRIES..self.question.inputs.len() {
            if let Some(difference) = self.try_first(index)? {
                return Ok(Verdict::Different(difference));
            }
        }
        if hints.is_empty() {
            return Err(why);
        }
        self.first_rounds(start, hints).map_or(Err(why), |found| Ok(Verdict::Different(found)))
    }

    /// Tries an input that nothing is known about. A run that can't be finished says nothing.
    fn try_first(&mut self, index: usize) -> Result<Found, GaveUp> {
        match self.try_input(index) {
            Err(why) if !why.timed_out => Ok(None),
            answer => answer,
        }
    }

    /// Follows the proposed program for all inputs for which the original ends in this way. If the
    /// original has stopped at a meeting point, `place` is where the other one has to stop.
    pub(crate) fn compare_end(
        &mut self,
        mut original: State,
        proposed: &State,
        place: Option<i64>,
        part: &mut Part,
    ) -> Result<Found, GaveUp> {
        if self.facts.null_unmapped {
            self.exclude_null(&mut original);
        }
        if !self.question.is_possible(&original)? {
            return Ok(None);
        }
        if place.is_none() && !self.has_effects(&original, part)? {
            return Ok(None);
        }
        let start = self.follow(&original, proposed)?;
        let stops = place.into_iter().collect();
        let ends =
            self.on(1, |question, side| question.explore_until(side, vec![start], &stops))?;
        let mut unsure = None;
        self.conditions.extend(ends.iter().flat_map(|end| &end.path));
        for proposed in ends {
            match self.compare_joint(original.clone(), proposed, &mut part.met) {
                Ok(None) => {}
                Ok(Some(difference)) => return Ok(Some(difference)),
                Err(why) => unsure = unsure.or(Some(why)),
            }
        }
        unsure.map_or(Ok(None), Err)
    }

    /// Whether a finished run of the original has done anything that the proposed program has to do
    /// as well.
    fn has_effects(&mut self, original: &State, part: &mut Part) -> Result<bool, GaveUp> {
        let seen = observe(self.question, &self.sides[0], original.term)?;
        if let End::Refused(why) = &seen.end {
            self.refused = Some(why.clone());
        }
        if let End::Open(why) | End::Refused(why) = seen.end {
            return Err(GaveUp::because(format!("in the original, {why}")));
        }
        let is_defined = matches!(seen.end, End::Returned(_));
        part.is_defined |= is_defined;
        Ok(is_defined || !seen.calls.is_empty())
    }

    fn exclude_null(&mut self, original: &mut State) {
        let values = &mut self.question.context.values;
        for condition in touches_null(values, original) {
            let not = values.not(condition);
            original.assume(values, not);
        }
        original.witnesses.retain(|&index| {
            let input = &mut self.question.inputs[index];
            original.path.iter().all(|&condition| values.holds(condition, input))
        });
    }

    /// The start of the proposed program, knowing everything about the input that the end of the
    /// original says.
    fn follow(&mut self, original: &State, proposed: &State) -> Result<State, GaveUp> {
        let mut start = State {
            term: proposed.term,
            accesses: Vec::new(),
            replaced: Vec::new(),
            finished: false,
            met: None,
            ..original.clone()
        };
        self.repeat(1, &mut start, &original.replaced)?;
        Ok(start)
    }

    /// Replaces values that another state has replaced already.
    fn repeat(
        &mut self,
        side: usize,
        state: &mut State,
        replaced: &[(ValueId, ValueId)],
    ) -> Result<(), GaveUp> {
        self.on(side, |question, side| {
            replaced.iter().try_for_each(|&(old, new)| question.substitute(side, state, old, new))
        })
    }

    /// Compares two runs that have ended or met. `None` if they do the same for every input that
    /// gets there. Those that can go on are added to `met`.
    fn compare_joint(
        &mut self,
        mut original: State,
        proposed: State,
        met: &mut Vec<Joint>,
    ) -> Result<Found, GaveUp> {
        let new = proposed.replaced[original.replaced.len()..].to_vec();
        self.repeat(0, &mut original, &new)?;
        let mut open = vec![Joint { original, proposed }];
        let mut unsure = None;
        while let Some(joint) = open.pop() {
            match self.suspects(&joint) {
                Ok(suspects) => match self.settle(&joint, suspects) {
                    Ok(None) if joint.original.met.is_some() => met.push(joint),
                    Ok(None) => {}
                    Ok(difference) => return Ok(difference),
                    Err(why) => unsure = unsure.or(Some(why)),
                },
                Err(Problem::Obstacle(Obstacle::Depends(condition))) => {
                    open.extend(self.split(&joint, condition)?);
                }
                Err(Problem::Obstacle(_)) => {
                    unsure = Some(GaveUp::because("it isn't known which addresses are the same"));
                }
                Err(Problem::GaveUp(why)) => unsure = unsure.or(Some(why)),
            }
        }
        unsure.map_or(Ok(None), Err)
    }

    /// Two cases, one for each answer to whether some addresses meet.
    fn split(&mut self, joint: &Joint, condition: ValueId) -> Result<Vec<Joint>, GaveUp> {
        let count = joint.proposed.replaced.len();
        let proposed = joint.proposed.clone();
        let states = self.on(1, |question, side| question.split_on(side, proposed, condition))?;
        let mut cases = Vec::new();
        for proposed in states {
            let mut original = joint.original.clone();
            let new = proposed.replaced[count..].to_vec();
            self.repeat(0, &mut original, &new)?;
            cases.push(Joint { original, proposed });
        }
        Ok(cases)
    }

    /// Everything in which the runs may differ.
    fn suspects(&mut self, joint: &Joint) -> Result<Vec<Suspect>, Problem> {
        let seen = self.observe_both(joint).map_err(Problem::GaveUp)?;
        if let End::Open(why) | End::Refused(why) = &seen[1].end
            && joint.proposed.met.is_none()
            && self.question.is_possible(&joint.proposed).map_err(Problem::GaveUp)?
        {
            let reason = format!("in the proposed program, {why}");
            return Err(Problem::GaveUp(GaveUp::because(reason)));
        }
        let context = &mut self.question.context;
        let facts = std::mem::replace(&mut context.aliasing.facts, joint.proposed.facts.clone());
        let mut comparison = Comparison {
            values: &mut context.values,
            aliasing: &mut context.aliasing,
            frames: &self.frames,
            suspects: Vec::new(),
        };
        let [original, proposed] = &seen;
        let result = match original.end {
            _ if joint.proposed.met.is_some() => comparison.meeting(original, proposed),
            _ if joint.original.met.is_some() => comparison.no_meeting(original, proposed),
            // A called function may never return. So the calls before count in any case.
            End::Undefined(_) => comparison.calls(original, proposed, original.calls.len()),
            _ => comparison.all(original, proposed),
        };
        let result = result.map(|()| comparison.suspects);
        self.question.context.aliasing.facts = facts;
        result
    }

    fn observe_both(&mut self, joint: &Joint) -> Result<[Seen; 2], GaveUp> {
        Ok([
            observe(self.question, &self.sides[0], joint.original.term)?,
            observe(self.question, &self.sides[1], joint.proposed.term)?,
        ])
    }

    /// Looks for an input for which one of the suspects is a difference.
    fn settle(&mut self, joint: &Joint, suspects: Vec<Suspect>) -> Result<Found, GaveUp> {
        let mut unsure = None;
        for suspect in &suspects {
            match self.settle_one(joint, suspect) {
                Ok(None) => {}
                Ok(difference) => return Ok(difference),
                Err(why) => unsure = unsure.or(Some(why)),
            }
        }
        if let Some(why) = unsure {
            return Err(why);
        }
        self.check_accesses(joint).map(|()| None)
    }

    /// Looks for a clear difference first, because the caller surely sees that one.
    fn settle_one(&mut self, joint: &Joint, suspect: &Suspect) -> Result<Found, GaveUp> {
        match self.find(joint, suspect.clearly)? {
            None => self.find(joint, suspect.differs),
            found => Ok(found),
        }
    }

    /// An input for which a condition holds, and for which the programs were seen to differ. `None`
    /// if the condition never holds.
    fn find(&mut self, joint: &Joint, condition: ValueId) -> Result<Found, GaveUp> {
        let mut path = joint.proposed.path.clone();
        path.push(condition);
        let index = match self.question.possible(&path, &joint.proposed.witnesses) {
            Possible::No => return Ok(None),
            Possible::Yes(index) => index,
            Possible::Maybe(why) => return Err(why),
        };
        match self.try_input(index)? {
            Some(difference) => Ok(Some(difference)),
            None => {
                let original = observe(self.question, &self.sides[0], joint.original.term)?;
                Err(GaveUp::because(match original.end {
                    End::Undefined(_) => {
                        "a call differs, but after it the original does something undefined, unless the called function never returns"
                    }
                    _ => {
                        "the programs may differ, but they do the same for the input that was found"
                    }
                }))
            }
        }
    }

    fn check_accesses(&mut self, joint: &Joint) -> Result<(), GaveUp> {
        let values = &mut self.question.context.values;
        for condition in new_accesses(values, &joint.original, &joint.proposed, &self.frames) {
            let mut path = joint.proposed.path.clone();
            path.push(condition);
            match self.question.possible(&path, &joint.proposed.witnesses) {
                Possible::No => {}
                Possible::Yes(_) => {
                    return Err(GaveUp::because(
                        "the proposed program uses an address that the original doesn't use, and it isn't known whether that is possible",
                    ));
                }
                Possible::Maybe(why) => return Err(why),
            }
        }
        Ok(())
    }

    /// Runs both programs on an input, and compares what they do.
    fn try_input(&mut self, index: usize) -> Result<Found, GaveUp> {
        let calls = usize::MAX;
        let mut ends = Vec::new();
        for (side, &program) in self.sides.iter_mut().zip(&self.programs) {
            let input = self.question.input_term(side, index, calls)?;
            let before = self.question.limit_steps(TRY_STEPS);
            let end = self.question.run(side, program, input);
            self.question.end_limit(before);
            ends.push(end?);
        }
        let mut seen = Vec::new();
        for (side, &end) in self.sides.iter().zip(&ends) {
            seen.push(observe(self.question, side, end)?);
        }
        let Some(what) = self.first_difference(index, &seen[0], &seen[1])? else {
            return Ok(None);
        };
        let calls = seen.iter().map(|seen| seen.calls.len()).max().unwrap_or(0);
        self.report(index, calls, what).map(Some)
    }

    /// The first thing that two runs without unknown values did differently.
    fn first_difference(
        &mut self,
        index: usize,
        original: &Seen,
        proposed: &Seen,
    ) -> Result<Option<What>, GaveUp> {
        if !matches!(original.end, End::Returned(_))
            || matches!(proposed.end, End::Open(_) | End::Refused(_))
        {
            return Ok(None);
        }
        let frames = self.known_frames(index);
        let suspects = self.suspects_of_runs(&frames, original, proposed)?;
        let values = &self.question.context.values;
        let is_true = |suspect: &&Suspect| {
            values.as_number(suspect.clearly).is_some_and(|number| number.bit(0))
        };
        let first = suspects.iter().find(is_true);
        Ok(first.map(|suspect| {
            let address = suspect.address.and_then(|address| values.as_number(address));
            address.map_or(suspect.what.clone(), |address| suspect.what.clone().at(address))
        }))
    }

    /// What can differ between two runs without unknown values.
    fn suspects_of_runs(
        &mut self,
        frames: &[Frame],
        original: &Seen,
        proposed: &Seen,
    ) -> Result<Vec<Suspect>, GaveUp> {
        let context = &mut self.question.context;
        let private = context.aliasing.private.take();
        let mut comparison = Comparison {
            values: &mut context.values,
            aliasing: &mut context.aliasing,
            frames,
            suspects: Vec::new(),
        };
        let result = comparison.all(original, proposed);
        let suspects = comparison.suspects;
        context.aliasing.private = private;
        match result {
            Ok(()) => Ok(suspects),
            Err(Problem::GaveUp(why)) => Err(why),
            // Every address is known.
            Err(Problem::Obstacle(_)) => Ok(Vec::new()),
        }
    }

    /// The stack frames for one input.
    fn known_frames(&mut self, index: usize) -> Vec<Frame> {
        let values = &mut self.question.context.values;
        let input = &mut self.question.inputs[index];
        let known = |frame: &Frame| {
            let pointer = frame.pointer.address(values, 0);
            let number = values.evaluate(pointer, input);
            let pointer = values.number(values.width(pointer), &number);
            Frame { pointer: ferrule_symbolic::Place::new(values, pointer, 0), end: frame.end }
        };
        self.frames.iter().map(known).collect()
    }

    fn report(
        &mut self,
        index: usize,
        calls: usize,
        what: What,
    ) -> Result<Box<Difference>, GaveUp> {
        let (mut did, mut at) = (Vec::new(), [None, None]);
        let (mut inputs, mut called) = (Vec::new(), Vec::new());
        for (number, side) in self.sides.iter_mut().enumerate() {
            let program = self.programs[number];
            let input = self.question.input_term(side, index, calls)?;
            let end = self.question.run(side, program, input)?;
            did.push(trace::describe(side, end, &what));
            at[number] = trace::find(self.question, side, (program, input), &what);
            inputs.push(input);
            called.push(side.cell(end, "<calls>"));
        }
        let did = did.try_into().expect("there is one for each program");
        Ok(Box::new(Difference { input: inputs[0], what, did, at, calls: called[0] }))
    }
}

/// What has come out for a part of the programs.
pub(crate) enum Settled {
    Same(Part),
    Different(Box<Difference>),
}
