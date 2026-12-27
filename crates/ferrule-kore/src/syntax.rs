//! KORE as it is written: modules, sentences and patterns.
//!
//! The documentation of K's Haskell backend describes the format. Names are borrowed from the text
//! that was parsed.

use crate::Error;
use std::borrow::Cow;

/// A KORE file: a definition with its modules.
#[derive(Clone, Default, Debug)]
pub struct File<'a> {
    /// The attributes in front of the first module.
    pub attributes: Vec<PatternId>,
    /// The modules, in order.
    pub modules: Vec<Module<'a>>,
    /// Every pattern in the file.
    pub patterns: Patterns<'a>,
}

/// `module NAME … endmodule`.
#[derive(Clone, Debug)]
pub struct Module<'a> {
    /// The name.
    pub name: &'a str,
    /// What is in it, in order.
    pub sentences: Vec<Sentence<'a>>,
    /// The attributes after `endmodule`.
    pub attributes: Vec<PatternId>,
}

/// One sentence of a module.
#[derive(Clone, Debug)]
pub struct Sentence<'a> {
    /// What it declares.
    pub kind: SentenceKind<'a>,
    /// Its attributes.
    pub attributes: Vec<PatternId>,
    /// The byte of the text where it starts.
    pub offset: usize,
}

/// What a sentence declares.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SentenceKind<'a> {
    /// `import MODULE`
    Import(&'a str),
    /// `sort` or `hooked-sort`
    Sort {
        /// Whether a built-in type implements it.
        hooked: bool,
        /// The name.
        name: &'a str,
        /// The names of its sort parameters.
        parameters: Vec<&'a str>,
    },
    /// `symbol`, `hooked-symbol` or `alias`
    Symbol {
        /// Whether a built-in operation implements it.
        hooked: bool,
        /// The name.
        name: &'a str,
        /// The names of its sort parameters.
        parameters: Vec<&'a str>,
        /// The sorts of its arguments.
        args: Vec<Sort<'a>>,
        /// The sort of the result.
        result: Sort<'a>,
        /// For an alias, the two sides of `where … := …`.
        alias: Option<(PatternId, PatternId)>,
    },
    /// `axiom` or `claim`
    Axiom {
        /// Whether it says `claim`.
        claim: bool,
        /// The names of its sort parameters.
        parameters: Vec<&'a str>,
        /// What holds.
        pattern: PatternId,
    },
}

/// A sort such as `SortMInt{Sort8{}}`, or a sort parameter such as `R`.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Sort<'a> {
    /// The name.
    pub name: &'a str,
    /// The arguments. A parameter has `None`, because it is written without braces.
    pub args: Option<Vec<Sort<'a>>>,
}

/// The number of a pattern in [`Patterns`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PatternId(u32);

/// Every pattern of a file.
///
/// Patterns point to each other by number and not by reference, so that a very deep one needs no
/// deep recursion, not even to be freed.
#[derive(Clone, Default, Debug)]
pub struct Patterns<'a> {
    patterns: Vec<Pattern<'a>>,
    offsets: Vec<usize>,
}

/// One pattern.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Pattern<'a> {
    /// `X:Sort{}` or `@X:Sort{}`, where the name keeps its `@`.
    Variable {
        /// The name.
        name: &'a str,
        /// The sort.
        sort: Sort<'a>,
    },
    /// Text in quotes, with the escapes already replaced.
    String(Cow<'a, str>),
    /// A symbol, or a connective such as `\and`, with sorts in braces and arguments.
    Application {
        /// The name. A connective keeps its backslash.
        symbol: &'a str,
        /// The sorts in braces.
        sorts: Vec<Sort<'a>>,
        /// The arguments.
        args: Vec<PatternId>,
    },
}

impl<'a> Patterns<'a> {
    /// Adds a pattern. Its arguments must have been added before it.
    pub fn add(&mut self, pattern: Pattern<'a>, offset: usize) -> PatternId {
        let id = PatternId(u32::try_from(self.patterns.len()).expect("fewer than 2^32 patterns"));
        self.patterns.push(pattern);
        self.offsets.push(offset);
        id
    }

    /// The pattern with this number.
    pub fn get(&self, id: PatternId) -> &Pattern<'a> {
        &self.patterns[id.0 as usize]
    }

    /// The byte of the text where the pattern starts.
    pub fn offset(&self, id: PatternId) -> usize {
        self.offsets[id.0 as usize]
    }
}

impl<'a> File<'a> {
    /// Parses a KORE file. `file` is only its name, for errors.
    pub fn parse(file: &str, text: &'a str) -> Result<File<'a>, Error> {
        crate::parser::Parser::new(file, text).file()
    }
}

/// Parses text that holds one pattern and nothing else.
pub fn parse_pattern<'a>(file: &str, text: &'a str) -> Result<(Patterns<'a>, PatternId), Error> {
    crate::parser::Parser::new(file, text).only_pattern()
}
