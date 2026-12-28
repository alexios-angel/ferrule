//! Answers as plain data. A definition keeps those that it has given, because the same question
//! gets the same answer again.

use ferrule_term::{Store, TermId};
use num_bigint::BigInt;
use std::collections::HashMap;

/// All answers are forgotten when they use this many bytes.
// ponytail: throw away only the oldest ones, if a decompiler ever asks that much of one definition.
const FULL: usize = 64 << 20;

/// What Python gets, or a part of it.
#[derive(Clone)]
pub(crate) enum Part {
    None,
    Flag(bool),
    Number(BigInt),
    Text(String),
    /// A term in the store that comes with the answer.
    Term(TermId),
    Tuple(Vec<Part>),
    Dict(Vec<(Part, Part)>),
    /// An object of this class in `python/ferrule/_answers.py`, made from these arguments. The last
    /// ones have names.
    Object(&'static str, Vec<Part>, Vec<(&'static str, Part)>),
}

impl Part {
    /// An object without named arguments.
    pub(crate) fn object<const N: usize>(class: &'static str, args: [Part; N]) -> Part {
        Part::Object(class, args.into(), Vec::new())
    }

    /// Several texts.
    pub(crate) fn texts(texts: impl IntoIterator<Item = String>) -> Part {
        Part::Tuple(texts.into_iter().map(Part::Text).collect())
    }

    /// Texts by other texts.
    pub(crate) fn dict(entries: impl IntoIterator<Item = (String, String)>) -> Part {
        let text = |(key, value)| (Part::Text(key), Part::Text(value));
        Part::Dict(entries.into_iter().map(text).collect())
    }

    fn terms(&mut self) -> Vec<&mut TermId> {
        match self {
            Part::None | Part::Flag(_) | Part::Number(_) | Part::Text(_) => Vec::new(),
            Part::Term(term) => vec![term],
            Part::Tuple(parts) => parts.iter_mut().flat_map(Part::terms).collect(),
            Part::Dict(entries) => entries
                .iter_mut()
                .flat_map(|(a, b)| a.terms().into_iter().chain(b.terms()))
                .collect(),
            Part::Object(_, args, named) => {
                let named = named.iter_mut().map(|(_, part)| part);
                args.iter_mut().chain(named).flat_map(Part::terms).collect()
            }
        }
    }

    /// The same with its terms in another store.
    pub(crate) fn moved(mut self, from: &Store, to: &mut Store) -> Part {
        let terms = self.terms();
        let moved = to.import(from, terms.iter().map(|term| **term).collect::<Vec<TermId>>());
        terms.into_iter().zip(moved).for_each(|(term, moved)| *term = moved);
        self
    }
}

/// The content of a question: what is asked, how many steps and bytes it may use, and the program.
/// The limit on time isn't in it, since an answer that the clock has cut short isn't kept.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Content {
    pub(crate) question: String,
    pub(crate) steps: u64,
    pub(crate) memory: usize,
    pub(crate) program: TermId,
}

/// The answers that a definition has given, and a store for the terms in the questions and answers.
pub(crate) struct Known {
    store: Store,
    answers: HashMap<Content, Part>,
}

impl Known {
    /// Nothing is known yet, and the store is empty.
    pub(crate) fn new(store: Store) -> Known {
        Known { store, answers: HashMap::new() }
    }

    /// Whether it is time to forget everything.
    pub(crate) fn is_full(&self) -> bool {
        self.store.bytes_used() > FULL
    }

    /// The question with its program in the store here.
    fn own(&mut self, content: &Content, from: &Store) -> Content {
        let [program] = self.store.import(from, [content.program]);
        Content { program, ..content.clone() }
    }

    /// The answer that a question got before. `store` has the question, and gets the terms of the
    /// answer.
    pub(crate) fn find(&mut self, content: &Content, store: &mut Store) -> Option<Part> {
        let content = self.own(content, store);
        let answer = self.answers.get(&content)?.clone();
        Some(answer.moved(&self.store, store))
    }

    /// Remembers the answer to a question. The terms of both are in `store`.
    pub(crate) fn keep(&mut self, content: &Content, answer: Part, store: &Store) {
        let content = self.own(content, store);
        let answer = answer.moved(store, &mut self.store);
        self.answers.insert(content, answer);
    }
}
