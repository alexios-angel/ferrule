//! The attributes that K writes behind a sentence, such as `priority{}("25")`.

use crate::names::readable;
use crate::syntax::{Pattern, PatternId, Patterns};

/// The attributes of one sentence.
#[derive(Clone, Copy)]
pub(crate) struct Attributes<'f, 'a> {
    pub(crate) patterns: &'f Patterns<'a>,
    pub(crate) list: &'f [PatternId],
}

/// The attributes that change what a sentence means. The loader reads each of them by name.
const USED: &[&str] = &[
    "anywhere",
    "concat",
    "concrete",
    "element",
    "function",
    "hook",
    "label",
    "nat",
    "org'Stop'kframework'Stop'attributes'Stop'Location",
    "org'Stop'kframework'Stop'attributes'Stop'Source",
    "owise",
    "priority",
    "simplification",
    "symbolic",
    "subsort",
    "symbol-overload",
    "topCellInitializer",
    "trusted",
    "unit",
];

/// The attributes of axioms that say something about a symbol or a sort. The engine knows these
/// facts already, so such an axiom isn't a rule.
const FACTS: &[&str] = &["assoc", "comm", "constructor", "functional", "idem", "subsort", "unit"];

/// The attributes that change nothing, or nothing in a run where everything is known.
const WITHOUT_EFFECT: &[&str] = &[
    "UNIQUE'Unds'ID",
    "cell",
    "cool",
    "cool-like",
    "freshGenerator",
    "hasDomainValues",
    "heat",
    "impure",
    "injective",
    "macro",
    "preserves-definedness",
    "smt-hook",
    "smtlib",
    "sortInjection",
    "symbol'Kywd'",
    "token",
    "total",
    "update",
];

impl<'f, 'a> Attributes<'f, 'a> {
    /// The arguments of the attribute with this name, if it is there.
    pub(crate) fn find(self, name: &str) -> Option<&'f [PatternId]> {
        self.list.iter().find_map(|&id| match self.patterns.get(id) {
            Pattern::Application { symbol, args, .. } if *symbol == name => Some(&args[..]),
            _ => None,
        })
    }

    pub(crate) fn has(self, name: &str) -> bool {
        self.find(name).is_some()
    }

    /// The text in an attribute such as `priority{}("25")`.
    pub(crate) fn text(self, name: &str) -> Option<&'f str> {
        match self.patterns.get(*self.find(name)?.first()?) {
            Pattern::String(text) => Some(text),
            _ => None,
        }
    }

    /// The symbols or sorts in an attribute such as `unit{}(Lbl'Stop'Map{}())`.
    pub(crate) fn application(self, name: &str) -> Option<&'f Pattern<'a>> {
        self.find(name)?.first().map(|&id| self.patterns.get(id))
    }

    /// What makes the sentence a fact about a symbol or a sort, if it is one.
    pub(crate) fn fact(self) -> Option<&'static str> {
        FACTS.iter().copied().find(|name| self.has(name))
    }

    /// The first attribute that Ferrule doesn't know, with a message.
    pub(crate) fn unsupported(self) -> Option<(PatternId, String)> {
        self.list.iter().find_map(|&id| match self.patterns.get(id) {
            Pattern::Application { symbol, .. } => {
                let known = [USED, FACTS, WITHOUT_EFFECT].iter().any(|list| list.contains(symbol));
                let message = || format!("the attribute '{}' isn't supported", readable(symbol));
                (!known).then(|| (id, message()))
            }
            _ => Some((id, "an attribute has to be a name".to_owned())),
        })
    }
}
