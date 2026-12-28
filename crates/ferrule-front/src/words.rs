//! What everything in a `.k` file is made of: words, signs and strings.
//!
//! The grammars here are written with chumsky. A function gives a small part of a grammar, and larger
//! parts are put together from those. Each part goes past the white space behind it.

use crate::source::{Place, Problem};
use chumsky::error::{RichPattern, RichReason};
use chumsky::input::{Input as _, WithContext};
use chumsky::prelude::*;
use ferrule_kore::unquote;

/// A piece of a text, together with the place where that text starts in its file.
type Span = SimpleSpan<usize, Place>;
type Input<'a> = WithContext<Span, &'a str>;
type Fault<'a> = Rich<'a, char, Span>;

type Extra<'a> = extra::Err<Fault<'a>>;

/// A part of a grammar that gives a `T`. It is in a box, because the type of a part names everything
/// that the part is made of. Without boxes, those names take more than 100 MB of debug information.
pub(crate) type Part<'a, T> = Boxed<'a, 'a, Input<'a>, T, Extra<'a>>;

/// Reads a whole text, which starts at this place.
pub(crate) fn read<'a, T>(
    grammar: impl Parser<'a, Input<'a>, T, Extra<'a>>,
    start: Place,
    text: &'a str,
) -> Result<T, Problem> {
    let result = grammar.padded().parse(text.with_context(start)).into_result();
    result.map_err(|faults| (place(*faults[0].span()), explain(&faults[0], text)))
}

fn place(span: Span) -> Place {
    span.context().after(span.start)
}

fn explain(fault: &Fault, text: &str) -> String {
    let expected = match fault.reason() {
        RichReason::Custom(message) => return message.clone(),
        RichReason::ExpectedFound { expected, .. } => expected.iter(),
    };
    let expected = expected.filter_map(|pattern| match pattern {
        RichPattern::Label(label) => Some(label.to_string()),
        RichPattern::Token(sign) => Some(format!("'{}'", **sign)),
        _ => None,
    });
    let expected: Vec<String> = expected.collect();
    let next = text[fault.span().start..].chars().take_while(|c| !c.is_whitespace());
    let next: String = next.take(20).collect();
    let found = if next.is_empty() { "the end".to_owned() } else { format!("'{next}'") };
    if expected.is_empty() {
        return format!("{found} doesn't fit here");
    }
    format!("expected {} here, found {found}", expected.join(" or "))
}

fn fault<'a>((place, message): Problem) -> Fault<'a> {
    Rich::custom(Span::new(place, 0..0), message)
}

/// Refuses what this part gives if it has such a problem.
pub(crate) fn checked<'a, T: 'a>(
    part: impl Parser<'a, Input<'a>, T, Extra<'a>> + 'a,
    check: impl Fn(&T) -> Result<(), Problem> + 'a,
) -> Part<'a, T> {
    let checked = part.validate(move |found, _, faults| {
        check(&found).unwrap_or_else(|problem| faults.emit(fault(problem)));
        found
    });
    checked.boxed()
}

/// What a part gives, and where it starts.
pub(crate) fn placed<'a, T: 'a>(
    part: impl Parser<'a, Input<'a>, T, Extra<'a>> + 'a,
) -> Part<'a, (Place, T)> {
    part.map_with(|found, extra| (place(extra.span()), found)).boxed()
}

/// All such characters that come next, if this test allows them together. There is at least one.
pub(crate) fn token<'a>(
    is_inside: impl Fn(char) -> bool + 'a,
    allows: impl Fn(&str) -> bool + 'a,
) -> Part<'a, &'a str> {
    let characters = select! { character if is_inside(character) => () }.repeated().at_least(1);
    characters.to_slice().filter(move |&found| allows(found)).boxed()
}

/// This word. It doesn't count at the start of a longer one.
pub(crate) fn word<'a>(wanted: &'static str) -> Part<'a, ()> {
    let is_inside = |c: char| c.is_ascii_alphanumeric() || c == '-';
    let word = token(is_inside, move |found| found == wanted).ignored();
    word.labelled(format!("'{wanted}'")).padded().boxed()
}

/// A name of a module, a sort or the like. An error says what it is a name for.
pub(crate) fn name<'a>(what: &'static str) -> Part<'a, String> {
    token(is_name, |_| true).map(str::to_owned).labelled(what).padded().boxed()
}

pub(crate) fn is_name(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '-' || character == '_' || character == '#'
}

/// This sign.
pub(crate) fn sign<'a>(sign: &'static str) -> Part<'a, ()> {
    just(sign).ignored().padded().boxed()
}

/// A string with its quotes. It ends in its line.
pub(crate) fn quoted<'a>() -> Part<'a, &'a str> {
    let sign = |sign| just(sign).labelled("the end of the string");
    let escape = sign('\\').then(none_of('\n')).ignored();
    let characters = none_of("\\\"\n").ignored().or(escape).repeated();
    characters.delimited_by(just('"'), sign('"')).to_slice().boxed()
}

/// The text of a string.
pub(crate) fn string<'a>() -> Part<'a, String> {
    let text = placed(quoted()).validate(|(place, quoted), _, faults| match unquote(quoted) {
        Ok(text) => text.into_owned(),
        Err((at, message)) => {
            faults.emit(fault((place.after(at), message.to_owned())));
            String::new()
        }
    });
    text.labelled("a string").padded().boxed()
}
