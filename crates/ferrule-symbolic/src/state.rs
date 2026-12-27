//! One way that a run with unknown values can go.

use crate::hooks::Access;
use crate::op::Op;
use crate::value::{Node, ValueId, Values};
use ferrule_term::TermId;
use std::collections::{BTreeSet, HashMap};

/// A configuration, and what has to be true of the input to get there.
#[derive(Clone, Debug)]
pub struct State {
    /// The configuration.
    pub term: TermId,
    /// All of these hold, in the order in which they were decided.
    pub path: Vec<ValueId>,
    /// What is known about single conditions because of that.
    pub facts: HashMap<ValueId, bool>,
    /// How it was decided which addresses meet. Only runs with the same cases are merged, so that
    /// the places in a memory always have one address.
    pub cases: BTreeSet<(ValueId, bool)>,
    /// What was put in the place of what because of that, the first one first.
    pub replaced: Vec<(ValueId, ValueId)>,
    /// Inputs that get here, by their number.
    pub witnesses: Vec<usize>,
    /// What was read and written in a memory that others can see.
    pub accesses: Vec<Access>,
    /// No rule fits any more.
    pub finished: bool,
    /// It has stopped at a place where another program can meet it.
    pub met: Option<i64>,
}

impl State {
    /// A state about which nothing is known yet.
    pub fn new(term: TermId, witnesses: Vec<usize>) -> State {
        State {
            term,
            path: Vec::new(),
            facts: HashMap::new(),
            cases: BTreeSet::new(),
            replaced: Vec::new(),
            witnesses,
            accesses: Vec::new(),
            finished: false,
            met: None,
        }
    }

    /// Notes that a condition holds or doesn't hold here, and what follows at once from that.
    pub fn learn(&mut self, values: &mut Values, condition: ValueId, holds: bool) {
        let mut open = vec![(condition, holds)];
        while let Some((condition, holds)) = open.pop() {
            if values.as_number(condition).is_some() || self.facts.contains_key(&condition) {
                continue;
            }
            self.facts.insert(condition, holds);
            open.push((values.not(condition), !holds));
            let Node::Op(op, args) = values.node(condition) else { continue };
            match (op, holds) {
                (Op::And, true) | (Op::Or, false) => {
                    open.extend(args.iter().map(|&arg| (arg, holds)));
                }
                (Op::Not, _) => open.push((args[0], !holds)),
                _ => {}
            }
        }
    }

    /// Adds a condition to the path.
    pub fn assume(&mut self, values: &mut Values, condition: ValueId) {
        self.learn(values, condition, true);
        if values.as_number(condition).is_none() {
            self.path.push(condition);
        }
    }
}
