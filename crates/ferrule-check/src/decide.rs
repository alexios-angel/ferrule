//! Decides whether two programs do the same: first with some inputs, and then for all of them.

use crate::check::{Check, Found, Joint, Settled};
use crate::loops::{FIRST_ROUNDS, Loops};
use crate::pair::{Match, Pair, Program, Verdict};
use ferrule_engine::Interrupted;
use ferrule_symbolic::{GaveUp, Question, Rules, Side, State};

/// So many concrete inputs are tried before anything else.
const FIRST_TRIES: usize = 4;

/// Whether the proposed program does the same as the original for every input for which the
/// original is defined.
pub fn equivalent(pair: &mut Pair, interrupted: Interrupted) -> Result<Verdict, GaveUp> {
    let mut question = Question::new(&pair.options, Rules::default(), interrupted);
    let Pair { original, proposed, facts, matching, .. } = pair;
    let rules =
        |program: &Program| Rules::new(program.engine.definition()).map_err(GaveUp::because);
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
        match Loops::new(self, hints).and_then(|mut loops| loops.prove(&start)) {
            Err(why) if !why.timed_out => self.search(why, start, hints),
            answer => answer,
        }
    }

    /// The first configurations.
    fn prepare(&mut self) -> Result<[State; 2], GaveUp> {
        let [a, b] = &mut self.sides;
        let [first, second] = self.programs;
        let arguments = self.question.arguments(&mut [(&mut *a, first), (&mut *b, second)])?;
        for (side, program) in [(&mut *a, first), (&mut *b, second)] {
            self.frames.extend(self.question.frame(side, program)?);
        }
        self.frames.dedup();
        if self.facts.private_frame {
            self.question.context.aliasing.private = self.frames.first().copied();
        }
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

    /// Follows the first rounds as they are. That proves nothing, but can show a difference.
    fn first_rounds(&mut self, start: Joint, hints: &[Match]) -> Found {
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
}
