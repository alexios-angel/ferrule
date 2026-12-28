//! Looks for a good place to start a recording.

use super::known::Known;
use ferrule_term::TermId;
use hashbrown::HashMap;

/// Looks for the best stop in a loop.
#[derive(Default)]
pub(super) struct Search {
    /// What came after the first item of each continuation, for the last configuration of each shape,
    /// and after how many steps that was.
    before: HashMap<TermId, (Vec<TermId>, u64)>,
    best: Option<Best>,
}

/// The configuration of a round after which the least is left to be done.
struct Best {
    shape: TermId,
    rests: Vec<TermId>,
    /// The step at which the round is over.
    end: u64,
}

impl Search {
    /// Whether the program has come back to the best place to stop at.
    pub(super) fn is_best(
        &mut self,
        known: &Known,
        configuration: TermId,
        shape: TermId,
        step: u64,
    ) -> bool {
        let Known { shapes, store, .. } = known;
        let rests = shapes.rests(store, configuration);
        if let Some(best) = &mut self.best {
            if best.shape == shape && shapes.all_end_with(store, &rests, &best.rests) {
                return step >= best.end;
            }
            // As much is left to be done after each step of the same item, and the first one of these
            // is as good as any.
            let is_other = step < best.end && best.rests != rests;
            if is_other && shapes.all_end_with(store, &best.rests, &rests) {
                (best.shape, best.rests) = (shape, rests);
            }
            return false;
        }
        if let Some((old, at)) = self.before.get(&shape)
            && shapes.all_end_with(store, &rests, old)
        {
            self.best = Some(Best { shape, rests, end: 2 * step - at });
            return false;
        }
        self.before.insert(shape, (rests, step));
        false
    }
}
