//! What is certain at a stop, because every way that leads there has found it out already.
//!
//! Most of the questions in a round are about things that no round changes, such as what the program
//! has printed. Once a round has asked them, the next one doesn't have to.

use super::Stopover;
use super::code::Path;
use super::record::{Operand, Origin, Question};
use std::collections::HashMap;

/// Some questions and their answers. They are about the values of one stop.
pub(super) type Facts = HashMap<Question, bool>;

/// The facts at each stop.
pub(super) fn find(stops: &[Stopover]) -> Vec<Facts> {
    let mut facts: Vec<Option<Facts>> = vec![None; stops.len()];
    let numbers = |stop: &Stopover| stop.origins.clone().into_iter().zip(0..).collect();
    let numbers: Vec<HashMap<Origin, u32>> = stops.iter().map(numbers).collect();
    for from in stops {
        for path in &from.paths {
            let new = at_end(from, path, &numbers[path.to]);
            match &mut facts[path.to] {
                Some(facts) => facts.retain(|question, answer| new.get(question) == Some(answer)),
                facts => *facts = Some(new),
            }
        }
    }
    facts.into_iter().map(Option::unwrap_or_default).collect()
}

/// What one way has found out, as facts about the values of the stop at its end. `numbers` has the
/// numbers of those.
fn at_end(from: &Stopover, path: &Path, numbers: &HashMap<Origin, u32>) -> Facts {
    let mut facts = Facts::new();
    // What the values at the start of the way are called at its end.
    let mut names: HashMap<Operand, Operand> = HashMap::new();
    for (&value, hole) in path.holes.iter().zip(0..) {
        let hole = Operand::Value(hole);
        match value {
            Operand::Value(_) => _ = names.entry(value).or_insert(hole),
            Operand::Known(_) => _ = facts.insert(Question::Equal(hole, value), true),
            Operand::KnownTerm(_) => _ = facts.insert(Question::Same(hole, value), true),
        }
    }
    let rename = |operand: &mut Operand, names: &HashMap<Operand, Operand>| match operand {
        Operand::Value(_) => names.get(operand).map(|name| *operand = *name).is_some(),
        _ => true,
    };
    for (origin, value) in from.origins.iter().zip(0..) {
        let value = Operand::Value(value);
        if *origin == Origin::Hole || names.contains_key(&value) {
            continue;
        }
        let mut origin = origin.clone();
        if origin.needs_mut().iter_mut().all(|need| rename(need, &names))
            && let Some(&name) = numbers.get(&origin)
        {
            names.insert(value, Operand::Value(name));
        }
    }
    for check in &path.checks {
        let mut question = check.question;
        if question.needs_mut().all(|need| rename(need, &names)) {
            facts.insert(question, check.answer);
        }
    }
    facts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::record::{Check, Operation};
    use ferrule_term::{SymbolId, TermId};

    const KEY: Operand = Operand::KnownTerm(TermId(1));

    fn path(holes: Vec<Operand>, answers: &[(Question, bool)]) -> Path {
        let check = |&(question, answer): &(Question, bool)| Check { question, answer };
        let checks = answers.iter().map(check).collect();
        Path { checks, to: 1, holes, steps: 1, applied: 1 }
    }

    fn stop(origins: Vec<Origin>, path: Path) -> Stopover {
        Stopover { shape: TermId(0), holes: Vec::new(), origins, paths: vec![path] }
    }

    /// The first stop has a map and a number, and the second one has them the other way round. One
    /// way leads from the first stop to the second one, and another from there back to itself.
    #[test]
    fn a_fact_needs_every_way() {
        let [zero, one, two, three] = [0, 1, 2, 3].map(Operand::Value);
        let symbol = |of, name| Question::Symbol(of, SymbolId(name));
        let less = |value, than| Question::Less(value, Operand::Known(than));
        let next = Origin::Computed(Operation::Add, [one, Operand::Known(1)]);
        let first = stop(
            vec![Origin::Hole, Origin::Hole, Origin::Got([zero, KEY]), next],
            path(
                vec![three, zero],
                &[
                    (Question::Has(zero, KEY), true),
                    (symbol(two, 7), true),
                    (symbol(two, 8), false),
                    // Nobody knows this number any more at the end.
                    (less(one, 5), true),
                    (less(three, 9), true),
                ],
            ),
        );
        let second = stop(
            vec![Origin::Hole, Origin::Hole, Origin::Got([one, KEY])],
            path(
                vec![Operand::Known(3), one],
                &[(Question::Has(one, KEY), true), (symbol(two, 7), true), (symbol(two, 8), true)],
            ),
        );
        let own = at_end(&first, &first.paths[0], &HashMap::from([(Origin::Got([one, KEY]), 2)]));
        let expected = [
            (Question::Has(one, KEY), true),
            (symbol(two, 7), true),
            (symbol(two, 8), false),
            (less(zero, 9), true),
        ];
        assert_eq!(own, Facts::from(expected));
        let both = Facts::from([(Question::Has(one, KEY), true), (symbol(two, 7), true)]);
        assert_eq!(find(&[first, second]), [Facts::new(), both]);
    }

    /// A number that is always the same at the end of a way doesn't have to be compared.
    #[test]
    fn what_a_hole_gets_is_a_fact() {
        let (number, term) = (Operand::Known(3), Operand::KnownTerm(TermId(5)));
        let from = stop(Vec::new(), path(vec![number, term], &[]));
        let facts = at_end(&from, &from.paths[0], &HashMap::new());
        let equal = Question::Equal(Operand::Value(0), number);
        let same = Question::Same(Operand::Value(1), term);
        assert_eq!(facts, Facts::from([(equal, true), (same, true)]));
    }
}
