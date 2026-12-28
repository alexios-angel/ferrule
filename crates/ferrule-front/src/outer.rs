//! What a `.k` file consists of: modules, `syntax` declarations and rules. The text of a rule stays as
//! it is here, because the syntax in it is the one that the file defines.

use crate::attributes::Attributes;
use crate::source::Place;

/// A module as it is written.
pub(crate) struct Module {
    pub(crate) name: String,
    pub(crate) place: Place,
    pub(crate) sentences: Vec<Sentence>,
}

impl Module {
    pub(crate) fn imports(&self) -> impl Iterator<Item = &Import> {
        self.sentences.iter().filter_map(|sentence| match sentence {
            Sentence::Import(import) => Some(import),
            _ => None,
        })
    }
}

pub(crate) struct Import {
    pub(crate) name: String,
    pub(crate) place: Place,
    /// Whoever imports this module sees nothing of a private import.
    pub(crate) public: bool,
}

pub(crate) enum Sentence {
    Import(Import),
    Syntax(Syntax),
    /// `syntax priority a > b`: each group binds tighter than the ones after it.
    Priority(Place, Vec<Vec<String>>),
    /// `syntax left a b`.
    Associativity(Place, Associativity, Vec<String>),
    /// `syntax lexical NAME = r"..."`.
    Lexical {
        name: String,
        regex: String,
    },
    Text(Text),
}

/// `syntax Exp ::= ...`, or `syntax Exp` alone, which only declares the sort.
pub(crate) struct Syntax {
    pub(crate) place: Place,
    /// The names between `{` and `}`, which stand for sorts or widths.
    pub(crate) parameters: Vec<String>,
    pub(crate) sort: String,
    pub(crate) attributes: Attributes,
    /// The blocks between `>`. Each binds tighter than the ones after it.
    pub(crate) blocks: Vec<Block>,
}

pub(crate) struct Block {
    pub(crate) associativity: Option<Associativity>,
    pub(crate) productions: Vec<Written>,
}

/// One alternative of a sort.
pub(crate) struct Written {
    pub(crate) place: Place,
    pub(crate) items: Vec<Item>,
    pub(crate) attributes: Attributes,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Item {
    Terminal(String),
    Sort(String),
    Regex(String),
    /// `List{Exp, ","}`, or `NeList` for one with at least one element.
    List {
        element: String,
        separator: String,
        nonempty: bool,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Associativity {
    Left,
    Right,
    Not,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TextKind {
    Rule,
    Context,
    Configuration,
    Claim,
}

/// A rule, a context, a claim or a configuration.
pub(crate) struct Text {
    pub(crate) kind: TextKind,
    pub(crate) place: Place,
    pub(crate) label: Option<String>,
    /// The text without its comments, each replaced by spaces.
    pub(crate) text: String,
    pub(crate) attributes: Attributes,
}

/// What a file asks for with `requires`, and its modules.
pub(crate) struct File {
    pub(crate) requires: Vec<(Place, String)>,
    pub(crate) modules: Vec<Module>,
}
