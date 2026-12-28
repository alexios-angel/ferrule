//! Compares one run of the original with the runs of the proposed program for the same inputs.

mod runs;

use crate::access::{new_accesses, touches_null};
use crate::compare::{Comparison, Problem, Seen, Suspect, observe};
use crate::pair::{Difference, Facts};
use ferrule_symbolic::{
    End, Frame, GaveUp, Obstacle, Possible, Question, Rules, Side, State, ValueId,
};
use ferrule_term::TermId;
use std::collections::BTreeMap;

/// So many rules may be applied in one part. If it takes more, there is probably another loop in it.
const PART_STEPS: u64 = 30_000;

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
    pub(crate) rules: [Rules; 2],
    pub(crate) programs: [TermId; 2],
    pub(crate) frames: Vec<Frame>,
    pub(crate) facts: Facts,
    pub(crate) refused: Option<String>,
    /// The conditions on the way through the last part of the original.
    pub(crate) conditions: Vec<ValueId>,
}

/// What has come out for one part.
pub(crate) struct Part {
    /// Whether the original can end normally in it.
    pub(crate) is_defined: bool,
    /// The runs that have met again.
    pub(crate) met: Vec<Joint>,
}

/// What has come out for a part of the programs.
pub(crate) enum Settled {
    Same(Part),
    Different(Box<Difference>),
}

/// A difference or nothing.
pub(crate) type Found = Option<Box<Difference>>;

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

    /// Follows the proposed program for all inputs for which the original ends in this way. If the
    /// original has stopped at a meeting point, `place` is where the other one has to stop.
    fn compare_end(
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
                Err(why) if why.timed_out => return Err(why),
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
            let found = match self.suspects(&joint) {
                Ok(suspects) => self.settle(&joint, suspects),
                Err(Problem::Obstacle(Obstacle::Depends(condition))) => {
                    open.extend(self.split(&joint, condition)?);
                    continue;
                }
                Err(Problem::Obstacle(_)) => {
                    unsure = Some(GaveUp::because("it isn't known which addresses are the same"));
                    continue;
                }
                Err(Problem::GaveUp(why)) => Err(why),
            };
            match found {
                Ok(None) if joint.original.met.is_some() => met.push(joint),
                Ok(None) => {}
                Ok(difference) => return Ok(difference),
                Err(why) if why.timed_out => return Err(why),
                Err(why) => unsure = unsure.or(Some(why)),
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
                Err(why) if why.timed_out => return Err(why),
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

    fn limited<T>(&mut self, steps: u64, work: impl FnOnce(&mut Self) -> T) -> T {
        let before = self.question.limit_steps(steps);
        let result = work(self);
        self.question.end_limit(before);
        result
    }

    /// Follows both programs until they end or meet again.
    pub(crate) fn part(
        &mut self,
        start: Joint,
        places: &BTreeMap<i64, i64>,
    ) -> Result<Settled, GaveUp> {
        let stops = places.keys().copied().collect();
        let steps = if places.is_empty() { u64::MAX } else { PART_STEPS };
        let ends = self.limited(steps, |check| {
            check.on(0, |question, side| question.explore_until(side, vec![start.original], &stops))
        })?;
        self.conditions = ends.iter().flat_map(|end| end.path.iter().copied()).collect();
        let mut unsure = None;
        let mut part = Part { is_defined: false, met: Vec::new() };
        for original in ends {
            let place = original.met.map(|place| places[&place]);
            let compared = self.limited(steps, |check| {
                check.compare_end(original, &start.proposed, place, &mut part)
            });
            match compared {
                Ok(None) => {}
                Ok(Some(difference)) => return Ok(Settled::Different(difference)),
                Err(why) if why.timed_out => return Err(why),
                // Another way to go can still have an input that settles it.
                Err(why) => unsure = unsure.or(Some(why)),
            }
        }
        unsure.map_or(Ok(Settled::Same(part)), Err)
    }
}
