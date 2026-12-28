//! What is asked about two programs, and what the answer says.

use crate::compare::What;
use ferrule_engine::Engine;
use ferrule_symbolic::Options;
use ferrule_term::{Store, TermId};
use std::collections::BTreeSet;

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
    pub options: Options,
    /// The simplification rules that the last answer relies on without a proof, by file and line.
    pub trusted: BTreeSet<String>,
    /// Why the language doesn't allow the original, if it turned out not to.
    pub refused: Option<String>,
}

impl<'a> Pair<'a> {
    /// Asks about two programs without hints, and without anything that may be relied on.
    pub fn new(original: Program<'a>, proposed: Program<'a>, options: Options) -> Pair<'a> {
        Pair {
            original,
            proposed,
            facts: Facts::default(),
            matching: Vec::new(),
            options,
            trusted: BTreeSet::new(),
            refused: None,
        }
    }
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
