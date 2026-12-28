//! The attributes in square brackets behind a sentence, such as `[left, strict(1)]`.

use crate::source::{Place, Problem, problem};
use crate::words::{Part, placed, quoted, string, token};
use chumsky::prelude::*;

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

use Sentences::{Cell, Claim, Context, Module, Production, Rule, Sort};

/// Every attribute that Ferrule knows, and where it may stand. Any other is refused by name.
///
/// To add one, add a line here, and use it where such sentences get their meaning: rules, claims and
/// contexts in `compile/rules.rs`, productions and sorts in `language/declare.rs`, and cells in
/// `cells.rs`.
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
pub(crate) struct Attribute {
    pub(crate) place: Place,
    pub(crate) name: String,
    /// The text in brackets behind it, which is empty if there are none.
    pub(crate) value: String,
}

impl FromIterator<Attribute> for Attributes {
    fn from_iter<T: IntoIterator<Item = Attribute>>(list: T) -> Attributes {
        Attributes { list: list.into_iter().collect() }
    }
}

impl Attributes {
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

/// A list in square brackets, such as `[left, strict(1)]`.
pub(crate) fn list<'a>() -> Part<'a, Attributes> {
    // Text in round brackets can hold more of them, and strings.
    let text = recursive(|text| {
        let plain = none_of("()\"").ignored();
        choice((quoted().ignored(), plain, text)).repeated().delimited_by(just('('), just(')'))
    });
    let text = text.to_slice().map(|text: &str| text[1..text.len() - 1].trim().to_owned());
    let value = string().delimited_by(just('('), just(')')).or(text);
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
    let name = token(is_name, |name| name.starts_with(|c: char| c.is_ascii_lowercase()));
    let attribute = placed(name.labelled("the name of an attribute").then(value.or_not()));
    let attribute = attribute.map(|(place, (name, value))| Attribute {
        place,
        name: name.to_owned(),
        value: value.unwrap_or_default(),
    });
    let list = attribute.padded().separated_by(just(',')).at_least(1).collect();
    list.delimited_by(just('['), just(']')).labelled("attributes").padded().boxed()
}
