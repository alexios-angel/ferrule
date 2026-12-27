//! The attributes in square brackets behind a sentence, such as `[left, strict(1)]`.

use crate::outer::{TextKind, string_length, unquote};
use crate::source::{Place, Problem, problem};

/// The kinds of sentences that have attributes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Sentences {
    Module,
    Sort,
    Production,
    Rule,
    Claim,
    Context,
    Configuration,
    Cell,
}

impl Sentences {
    pub(crate) fn of(kind: TextKind) -> Sentences {
        match kind {
            TextKind::Rule => Sentences::Rule,
            TextKind::Claim => Sentences::Claim,
            TextKind::Context => Sentences::Context,
            TextKind::Configuration => Sentences::Configuration,
        }
    }
}

use Sentences::{Cell, Claim, Context, Module, Production, Rule, Sort};

/// Every attribute that Ferrule knows, and where it may stand. Any other is refused by name.
/// To add one, add a line here and use it where [`Attributes::has`] or [`Attributes::text`] asks
/// for it.
const KNOWN: &[(&str, &[Sentences])] = &[
    // What a production means.
    ("alias", &[Production]),
    ("applyPriority", &[Production]),
    ("avoid", &[Production]),
    ("bracket", &[Production]),
    ("concat", &[Sort, Production]),
    ("element", &[Sort, Production]),
    ("freshGenerator", &[Production]),
    ("function", &[Production]),
    ("functional", &[Production]),
    ("group", &[Production, Rule, Claim, Context]),
    ("hook", &[Sort, Production]),
    ("hybrid", &[Production]),
    ("left", &[Production]),
    ("macro", &[Production, Rule]),
    ("non-assoc", &[Production]),
    ("overload", &[Production]),
    ("prec", &[Production]),
    ("prefer", &[Production]),
    ("result", &[Production, Context]),
    ("right", &[Production]),
    ("seqstrict", &[Production]),
    ("strict", &[Production]),
    ("symbol", &[Production]),
    ("token", &[Sort, Production]),
    ("total", &[Production]),
    ("unit", &[Sort, Production]),
    // What a rule means.
    ("anywhere", &[Rule]),
    ("concrete", &[Module, Rule]),
    ("label", &[Rule, Claim]),
    ("owise", &[Rule]),
    ("priority", &[Rule]),
    ("simplification", &[Rule]),
    ("stream", &[Cell, Rule]),
    ("symbolic", &[Rule]),
    ("trusted", &[Rule, Claim]),
    // What a claim means. It is about all paths anyway.
    ("all-path", &[Claim]),
    // What a cell means.
    ("exit", &[Cell]),
    ("initial", &[Cell]),
    ("multiplicity", &[Cell]),
    ("type", &[Cell]),
    // These change nothing here: how a term is printed, hints for other tools, or facts about an
    // operation that its table entry has as well.
    ("color", &[Production, Cell]),
    ("colors", &[Production]),
    ("comm", &[Production]),
    ("assoc", &[Production]),
    ("idem", &[Production]),
    ("deprecated", &[Production]),
    ("format", &[Production]),
    ("impure", &[Production]),
    ("injective", &[Production]),
    ("latex", &[Production]),
    ("preserves-definedness", &[Rule]),
    ("public", &[Module]),
    ("smt-hook", &[Production]),
    ("smtlib", &[Production]),
    ("unused", &[Production]),
    ("update", &[Production]),
];

/// The attributes of one sentence.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct Attributes {
    list: Vec<Attribute>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct Attribute {
    place: Place,
    name: String,
    value: String,
}

impl Attributes {
    /// Reads a list in square brackets from the start of a text, and gives its length as well.
    pub(crate) fn parse(place: Place, text: &str) -> Option<(usize, Attributes)> {
        let mut list = Vec::new();
        let mut at = 1;
        loop {
            at += text[at..].len() - text[at..].trim_start().len();
            let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
            let length = text[at..].find(|c| !allowed(c))?;
            let name = text[at..at + length].to_owned();
            if !name.starts_with(|c: char| c.is_ascii_lowercase()) {
                return None;
            }
            let start = place.after(at);
            at += length;
            let mut value = String::new();
            if text[at..].starts_with('(') {
                let length = nested_length(&text[at..])?;
                let inside = text[at + 1..at + length - 1].trim();
                let is_string = string_length(inside) == Some(inside.len());
                let is_string = is_string && inside.starts_with('"');
                value = if is_string { unquote(inside).ok()? } else { inside.to_owned() };
                at += length;
            }
            list.push(Attribute { place: start, name, value });
            at += text[at..].len() - text[at..].trim_start().len();
            match text[at..].chars().next()? {
                ',' => at += 1,
                ']' => return Some((at + 1, Attributes { list })),
                _ => return None,
            }
        }
    }

    /// Refuses the first attribute that isn't known on such a sentence.
    pub(crate) fn check(&self, on: Sentences) -> Result<(), Problem> {
        let known =
            |name: &str| KNOWN.iter().any(|(known, places)| *known == name && places.contains(&on));
        match self.list.iter().find(|attribute| !known(&attribute.name)) {
            Some(Attribute { place, name, .. }) => {
                let what = format!("{on:?}").to_lowercase();
                problem(*place, format!("the attribute '{name}' isn't supported on a {what}"))
            }
            None => Ok(()),
        }
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.text(name).is_some()
    }

    /// The text in brackets behind an attribute, which is empty if there are none.
    pub(crate) fn text(&self, name: &str) -> Option<&str> {
        self.list.iter().find(|attribute| attribute.name == name).map(|found| &found.value[..])
    }

    /// The place of an attribute, for errors.
    pub(crate) fn place(&self, name: &str) -> Option<Place> {
        self.list.iter().find(|attribute| attribute.name == name).map(|found| found.place)
    }

    /// A number in brackets, such as in `priority(25)`.
    pub(crate) fn number(&self, name: &str) -> Result<Option<i32>, Problem> {
        let Some(text) = self.text(name) else { return Ok(None) };
        let place = self.place(name).unwrap_or_default();
        let wrong = |_| (place, format!("'{name}' needs a number"));
        text.parse().map(Some).map_err(wrong)
    }

    /// Names separated by commas, such as in `group(a, b)`.
    pub(crate) fn names(&self, name: &str) -> impl Iterator<Item = &str> {
        let text = self.text(name).unwrap_or_default();
        text.split(',').map(str::trim).filter(|name| !name.is_empty())
    }

    pub(crate) fn add(&mut self, place: Place, name: &str, value: &str) {
        self.list.push(Attribute { place, name: name.to_owned(), value: value.to_owned() });
    }
}

/// The length of a text in round brackets, which can hold more of them, and strings.
fn nested_length(text: &str) -> Option<usize> {
    let mut depth = 0;
    let mut at = 0;
    while let Some(character) = text[at..].chars().next() {
        match character {
            '(' => depth += 1,
            ')' => depth -= 1,
            '"' => at += string_length(&text[at..])? - 1,
            _ => {}
        }
        at += character.len_utf8();
        if depth == 0 {
            return Some(at);
        }
    }
    None
}
