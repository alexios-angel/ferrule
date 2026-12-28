//! Compares two programs from one point where they meet to the next.
//!
//! The first part starts with the programs. Every other one starts at a meeting point in a loop,
//! with everything that is possible there. If the programs do the same in every part, and always
//! meet again, they do the same as a whole, however many rounds a loop takes.

use crate::check::{Check, Found, Joint, Part, Settled};
use crate::meeting::{Meeting, Sample, add_limits};
use crate::pair::{Match, Verdict};
use ferrule_symbolic::{GaveUp, State};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// So many parts are followed. What is known about a loop gets less with each of its rounds, and
/// after a few of them nothing changes any more.
const MOST_PARTS: usize = 64;

/// So many rounds are followed one by one when there is no proof.
pub(crate) const FIRST_ROUNDS: usize = 4;

/// So many ways through a round are followed further.
const MOST_WAYS: usize = 4;

/// The loops of a pair of programs.
pub(crate) struct Loops<'c, 'q, 'i, 'a> {
    check: &'c mut Check<'q, 'i, 'a>,
    meetings: Vec<Meeting>,
    /// The places in the proposed program, by those in the original.
    places: BTreeMap<i64, i64>,
    /// The points from where a part is still to be followed. `None` is the start.
    open: BTreeSet<Option<usize>>,
}

impl<'c, 'q, 'i, 'a> Loops<'c, 'q, 'i, 'a> {
    /// The loops that the hints name. Any other loop is followed to its end.
    pub(crate) fn new(
        check: &'c mut Check<'q, 'i, 'a>,
        hints: &[Match],
    ) -> Result<Loops<'c, 'q, 'i, 'a>, GaveUp> {
        Ok(Loops {
            check,
            meetings: meetings(hints)?,
            places: hints.iter().map(|hint| hint.places.into()).collect(),
            open: BTreeSet::from([None]),
        })
    }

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

    /// Compares the programs for every input.
    pub(crate) fn prove(&mut self, start: &Joint) -> Result<Verdict, GaveUp> {
        let mut is_ever_defined = false;
        for _ in 0..MOST_PARTS {
            let Some(from) = self.open.pop_first() else {
                let nothing = "the original is undefined for every input, or it never ends";
                return is_ever_defined.then_some(Verdict::Same).ok_or(GaveUp::because(nothing));
            };
            let joint = from.map_or(start, |number| self.start(number)).clone();
            let difference = match self.check.part(joint, &self.places) {
                Ok(Settled::Different(difference)) => Some(difference),
                Ok(Settled::Same(part)) => {
                    is_ever_defined |= part.is_defined;
                    self.arrive(from, part.met)?;
                    None
                }
                Err(why) => self.look_closer(from, why)?,
            };
            if let Some(difference) = difference {
                return Ok(Verdict::Different(difference));
            }
        }
        Err(GaveUp::because("too little stays the same from round to round"))
    }

    /// Takes in the runs that have met, and notes from where to go on.
    fn arrive(&mut self, from: Option<usize>, met: Vec<Joint>) -> Result<(), GaveUp> {
        let mut arrived: BTreeMap<usize, Vec<Joint>> = BTreeMap::new();
        for joint in met {
            let is_there = |meeting: &Meeting| Some(meeting.places[0]) == joint.original.met;
            let number = self.meetings.iter().position(is_there).expect("it has stopped at one");
            arrived.entry(number).or_default().push(joint);
        }
        // If a round has changed what is known at its own start, it has to be followed again. What
        // else it has given is out of date then.
        if let Some(own) = from
            && let Some(joints) = arrived.remove(&own)
            && self.learn(own, from, joints)?
        {
            self.open.insert(from);
            return Ok(());
        }
        for (number, joints) in arrived {
            if self.learn(number, from, joints)? {
                self.follow_again(number);
            }
        }
        Ok(())
    }

    /// After a round without an answer, tries to learn more about its loop. If nothing new comes
    /// out, there won't be an answer.
    fn look_closer(&mut self, from: Option<usize>, why: GaveUp) -> Result<Found, GaveUp> {
        let Some(number) = from.filter(|_| !why.timed_out) else { return Err(why) };
        let meeting = &mut self.meetings[number];
        let values = &mut self.check.question.context.values;
        add_limits(values, &self.check.conditions, &meeting.tag(), &mut meeting.limits);
        let mut joints = Vec::new();
        if !std::mem::replace(&mut meeting.has_looked_closer, true) {
            match self.exact_rounds(number)? {
                Settled::Different(difference) => return Ok(Some(difference)),
                Settled::Same(part) => joints = part.met,
            }
        }
        if !self.learn(number, self.meetings[number].samples[0].from, joints)? {
            return Err(after(&self.meetings[number], why));
        }
        self.follow_again(number);
        Ok(None)
    }

    /// Follows some rounds as they are, from the first way to get into the loop. What seems to stay
    /// the same after one round often doesn't after two.
    fn exact_rounds(&mut self, number: usize) -> Result<Settled, GaveUp> {
        let mut found = Vec::new();
        let mut open = vec![self.meetings[number].samples[0].joint.clone()];
        for round in 0..FIRST_ROUNDS {
            let tag = format!("_round{number}_{round}_");
            let mut next = Vec::new();
            for joint in open {
                let joint = self.with_calls(joint, &tag)?;
                match self.check.part(joint, &self.places) {
                    Ok(Settled::Same(part)) => next.extend(part.met),
                    Err(why) if why.timed_out => return Err(why),
                    // One way that isn't clear says nothing about the others.
                    Err(_) => {}
                    different => return different,
                }
            }
            next.retain(|joint| joint.original.met == Some(self.meetings[number].places[0]));
            next.truncate(MOST_WAYS);
            found.extend(next.iter().cloned());
            open = next;
        }
        Ok(Settled::Same(Part { is_defined: false, met: found }))
    }

    /// Two runs that have met, and go on with new calls.
    fn with_calls(&mut self, mut joint: Joint, tag: &str) -> Result<Joint, GaveUp> {
        let states = [&mut joint.original, &mut joint.proposed];
        for (side, state) in self.check.sides.iter_mut().zip(states) {
            state.term = self.check.question.allow_calls(side, state.term, tag)?;
            state.met = None;
        }
        Ok(joint)
    }

    /// Learns from some more runs what always holds at a point. Gives whether that has changed.
    fn learn(
        &mut self,
        number: usize,
        from: Option<usize>,
        joints: Vec<Joint>,
    ) -> Result<bool, GaveUp> {
        for joint in joints {
            let joint = self.without_calls(joint)?;
            self.meetings[number].samples.push(Sample { from, joint, known: HashMap::new() });
        }
        let meeting = &mut self.meetings[number];
        let Check { question, sides, frames, .. } = &mut *self.check;
        let start = meeting.learn(question, sides, frames);
        let start = start.map_err(|why| after(meeting, why))?;
        let is_new = meeting.start.as_ref().is_none_or(|old| !is_same_start(old, &start));
        meeting.start = Some(start);
        Ok(is_new)
    }

    /// The calls until now were compared. From here on, both programs make new ones.
    fn without_calls(&mut self, mut joint: Joint) -> Result<Joint, GaveUp> {
        let states = [&mut joint.original, &mut joint.proposed];
        for (side, state) in self.check.sides.iter_mut().zip(states) {
            state.term = self.check.question.forget_calls(side, state.term)?;
        }
        Ok(joint)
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
