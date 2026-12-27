//! Compares two programs from one point where they meet to the next.
//!
//! The first part starts with the programs. Every other one starts at a meeting point in a loop,
//! with everything that is possible there. If the programs do the same in every part, and always
//! meet again, they do the same as a whole, however many rounds a loop takes.

use crate::decide::{Check, Difference, Joint, Settled, Verdict};
use crate::meeting::{Meeting, Sample, add_limits};
use ferrule_symbolic::{GaveUp, State};
use ferrule_term::TermId;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A hint: the programs meet whenever they get to these places.
#[derive(Clone, Debug)]
pub struct Match {
    /// The place in the original, and the one in the proposed program.
    pub places: [i64; 2],
    /// What has the same value there: a register or stack slot of the original, for example, and a
    /// variable of the proposed program. Each is a term in the store of its program. Or else, why
    /// nobody can know what the hint means.
    pub variables: Result<Vec<[TermId; 2]>, String>,
}

/// So many parts are followed. What is known about a loop gets less with each of its rounds, and
/// after a few of them nothing changes any more.
const MOST_PARTS: usize = 64;

/// So many rules may be applied in one part. If it takes more, there is probably another loop in it.
const PART_STEPS: u64 = 30_000;

/// So many rounds are followed one by one when there is no proof.
const FIRST_ROUNDS: usize = 4;

/// So many ways through a round are followed further.
const MOST_WAYS: usize = 4;

/// What has come out for one part.
pub(crate) struct Part {
    /// Whether the original can end normally in it.
    pub(crate) is_defined: bool,
    /// The runs that have met again.
    pub(crate) met: Vec<Joint>,
}

/// The loops of a pair of programs.
struct Loops {
    meetings: Vec<Meeting>,
    /// The places in the proposed program, by those in the original.
    places: BTreeMap<i64, i64>,
    /// The points from where a part is still to be followed. `None` is the start.
    open: BTreeSet<Option<usize>>,
}

impl Loops {
    fn start(&self, number: usize) -> &Joint {
        self.meetings[number].start.as_ref().expect("only a point that was reached is open")
    }

    /// Follows the loop at a point again, because less is known there now. What was learned from
    /// runs that have started there is forgotten.
    fn follow_again(&mut self, changed: usize) {
        self.open.insert(Some(changed));
        for (number, meeting) in self.meetings.iter_mut().enumerate() {
            if number == changed {
                continue;
            }
            meeting.samples.retain(|sample| sample.from != Some(changed));
            if meeting.samples.iter().all(|sample| sample.from == Some(number)) {
                meeting.samples.clear();
                meeting.start = None;
                self.open.remove(&Some(number));
            }
        }
    }
}

impl Check<'_, '_, '_> {
    /// Compares the programs for every input. Without hints, this follows each loop to its end.
    pub(crate) fn prove(&mut self, start: Joint, hints: &[Match]) -> Result<Verdict, GaveUp> {
        let mut loops = Loops {
            meetings: meetings(hints)?,
            places: hints.iter().map(|hint| hint.places.into()).collect(),
            open: BTreeSet::from([None]),
        };
        let mut is_ever_defined = false;
        for _ in 0..MOST_PARTS {
            let Some(from) = loops.open.pop_first() else {
                let nothing = "the original is undefined for every input, or it never ends";
                return is_ever_defined.then_some(Verdict::Same).ok_or(GaveUp::because(nothing));
            };
            let joint = from.map_or(&start, |number| loops.start(number)).clone();
            let difference = match self.part(joint, &loops.places) {
                Ok(Settled::Different(difference)) => Some(difference),
                Ok(Settled::Same(part)) => {
                    is_ever_defined |= part.is_defined;
                    self.arrive(&mut loops, from, part.met)?;
                    None
                }
                Err(why) => self.look_closer(&mut loops, from, why)?,
            };
            if let Some(difference) = difference {
                return Ok(Verdict::Different(difference));
            }
        }
        Err(GaveUp::because("too little stays the same from round to round"))
    }

    /// Takes in the runs that have met, and notes from where to go on.
    fn arrive(
        &mut self,
        loops: &mut Loops,
        from: Option<usize>,
        met: Vec<Joint>,
    ) -> Result<(), GaveUp> {
        let mut arrived: BTreeMap<usize, Vec<Joint>> = BTreeMap::new();
        for joint in met {
            let is_there = |meeting: &Meeting| Some(meeting.places[0]) == joint.original.met;
            let number = loops.meetings.iter().position(is_there).expect("it has stopped at one");
            arrived.entry(number).or_default().push(joint);
        }
        // If a round has changed what is known at its own start, it has to be followed again. What
        // else it has given is out of date then.
        if let Some(own) = from
            && let Some(joints) = arrived.remove(&own)
            && self.learn(&mut loops.meetings[own], from, joints)?
        {
            loops.open.insert(from);
            return Ok(());
        }
        for (number, joints) in arrived {
            if self.learn(&mut loops.meetings[number], from, joints)? {
                loops.follow_again(number);
            }
        }
        Ok(())
    }

    /// After a round without an answer, tries to learn more about its loop. If nothing new comes
    /// out, there won't be an answer.
    fn look_closer(
        &mut self,
        loops: &mut Loops,
        from: Option<usize>,
        why: GaveUp,
    ) -> Result<Found, GaveUp> {
        let Some(number) = from.filter(|_| !why.timed_out) else { return Err(why) };
        let meeting = &mut loops.meetings[number];
        let values = &mut self.question.context.values;
        add_limits(values, &self.conditions, &meeting.tag(), &mut meeting.limits);
        let mut joints = Vec::new();
        if !std::mem::replace(&mut meeting.has_looked_closer, true) {
            match self.exact_rounds(meeting, &loops.places)? {
                Settled::Different(difference) => return Ok(Some(difference)),
                Settled::Same(part) => joints = part.met,
            }
        }
        if !self.learn(meeting, meeting.samples[0].from, joints)? {
            return Err(after(meeting, why));
        }
        loops.follow_again(number);
        Ok(None)
    }

    /// Follows some rounds as they are, from the first way to get into the loop. What seems to stay
    /// the same after one round often doesn't after two.
    fn exact_rounds(
        &mut self,
        meeting: &Meeting,
        places: &BTreeMap<i64, i64>,
    ) -> Result<Settled, GaveUp> {
        let mut found = Vec::new();
        let mut open = vec![meeting.samples[0].joint.clone()];
        for round in 0..FIRST_ROUNDS {
            let tag = format!("_round{}_{round}_", meeting.number);
            let mut next = Vec::new();
            for joint in open {
                let joint = self.with_calls(joint, &tag)?;
                match self.part(joint, places) {
                    Ok(Settled::Same(part)) => next.extend(part.met),
                    Err(why) if why.timed_out => return Err(why),
                    // One way that isn't clear says nothing about the others.
                    Err(_) => {}
                    different => return different,
                }
            }
            next.retain(|joint| joint.original.met == Some(meeting.places[0]));
            next.truncate(MOST_WAYS);
            found.extend(next.iter().cloned());
            open = next;
        }
        Ok(Settled::Same(Part { is_defined: false, met: found }))
    }

    /// Two runs that have met, and go on with new calls.
    fn with_calls(&mut self, mut joint: Joint, tag: &str) -> Result<Joint, GaveUp> {
        let states = [&mut joint.original, &mut joint.proposed];
        for (side, state) in self.sides.iter_mut().zip(states) {
            state.term = self.question.allow_calls(side, state.term, tag)?;
            state.met = None;
        }
        Ok(joint)
    }

    /// Learns from some more runs what always holds at a point. Gives whether that has changed.
    fn learn(
        &mut self,
        meeting: &mut Meeting,
        from: Option<usize>,
        joints: Vec<Joint>,
    ) -> Result<bool, GaveUp> {
        for joint in joints {
            let joint = self.without_calls(joint)?;
            meeting.samples.push(Sample { from, joint, known: HashMap::new() });
        }
        let start = meeting.learn(self.question, &mut self.sides, &self.frames);
        let start = start.map_err(|why| after(meeting, why))?;
        let is_new = meeting.start.as_ref().is_none_or(|old| !is_same_start(old, &start));
        meeting.start = Some(start);
        Ok(is_new)
    }

    /// The calls until now were compared. From here on, both programs make new ones.
    fn without_calls(&mut self, mut joint: Joint) -> Result<Joint, GaveUp> {
        let states = [&mut joint.original, &mut joint.proposed];
        for (side, state) in self.sides.iter_mut().zip(states) {
            state.term = self.question.forget_calls(side, state.term)?;
        }
        Ok(joint)
    }

    /// Follows the first rounds as they are. That proves nothing, but can show a difference.
    pub(crate) fn first_rounds(&mut self, start: Joint, hints: &[Match]) -> Found {
        let places = hints.iter().map(|hint| (hint.places[0], hint.places[1])).collect();
        let mut open = vec![start];
        for _ in 0..FIRST_ROUNDS {
            for joint in std::mem::take(&mut open) {
                match self.part(joint, &places) {
                    Ok(Settled::Different(difference)) => return Some(difference),
                    Ok(Settled::Same(part)) => open.extend(part.met),
                    // This only looks for something better than the reason that there is already.
                    Err(_) => {}
                }
            }
        }
        None
    }

    fn limited<T>(&mut self, steps: u64, work: impl FnOnce(&mut Self) -> T) -> T {
        let before = self.question.limit_steps(steps);
        let result = work(self);
        self.question.end_limit(before);
        result
    }

    /// Follows both programs until they end or meet again.
    fn part(&mut self, start: Joint, places: &BTreeMap<i64, i64>) -> Result<Settled, GaveUp> {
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

/// The meeting points that the hints name.
fn meetings(hints: &[Match]) -> Result<Vec<Meeting>, GaveUp> {
    for side in 0..2 {
        let places: BTreeSet<i64> = hints.iter().map(|hint| hint.places[side]).collect();
        if places.len() < hints.len() {
            return Err(GaveUp::because("two hints name the same place"));
        }
    }
    let new = |(number, hint): (usize, &Match)| Meeting {
        number,
        places: hint.places,
        variables: hint.variables.clone(),
        samples: Vec::new(),
        has_looked_closer: false,
        limits: Vec::new(),
        start: None,
    };
    Ok(hints.iter().enumerate().map(new).collect())
}

/// Says in which loop something wasn't clear.
fn after(meeting: &Meeting, why: GaveUp) -> GaveUp {
    if why.timed_out {
        return why;
    }
    let ([original, proposed], reason) = (meeting.places, why.reason);
    let reason = format!(
        "in the loop at {original:#x} in the original and {proposed} in the proposed program, {reason}"
    );
    GaveUp { reason, ..why }
}

fn is_same_start(a: &Joint, b: &Joint) -> bool {
    let is_same =
        |a: &State, b: &State| a.term == b.term && a.path == b.path && a.accesses == b.accesses;
    is_same(&a.original, &b.original) && is_same(&a.proposed, &b.proposed)
}

/// A difference or nothing.
pub(crate) type Found = Option<Box<Difference>>;
