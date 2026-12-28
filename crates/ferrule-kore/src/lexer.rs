//! The tokens of KORE text.

use logos::Logos;
use std::borrow::Cow;

/// Where in a piece of text something is wrong, and what. There is none for a character that can't
/// start a token.
type Fault = Option<(usize, &'static str)>;

#[derive(Logos, Clone, PartialEq, Eq, Debug)]
#[logos(error = Fault)]
#[logos(skip r"[ \t\r\n]+")]
#[logos(skip(r"//[^\n]*", allow_greedy = true))]
#[logos(skip r"/\*([^*]|\*+[^*/])*\*+/")]
pub(crate) enum Token<'a> {
    /// A name or keyword. A connective keeps its backslash and a set variable its `@`.
    #[regex(r"[\\@]?[a-zA-Z][a-zA-Z0-9'-]*")]
    #[regex(r"[\\@]", |_| Err(Some((0, "a name has to start with a letter"))))]
    Name(&'a str),
    #[regex(r#""([^"\\\n]|\\[^\n])*""#, |lexer| unquote(lexer.slice()).map_err(Some))]
    #[token("\"", |_| Err(Some((0, "this string never ends"))))]
    #[token("/*", |_| Err(Some((0, "this comment never ends"))))]
    String(Cow<'a, str>),
    /// One of `: { } ( ) [ ] ,`
    #[regex(r"[:{}()\[\],]", |lexer| lexer.slice().as_bytes()[0])]
    Punctuation(u8),
    /// `:=`
    #[token(":=")]
    Becomes,
    /// Comes after the last token.
    End,
}

impl Token<'_> {
    /// How the token is named in an error.
    pub(crate) fn describe(&self) -> String {
        match self {
            Token::Name(name) => format!("'{name}'"),
            Token::String(_) => "a string".to_owned(),
            Token::Punctuation(byte) => format!("'{}'", *byte as char),
            Token::Becomes => "':='".to_owned(),
            Token::End => "the end of the file".to_owned(),
        }
    }
}

/// The text of a string without its quotes and with its escapes replaced. Most strings have none, and
/// stay where they are. If an escape is wrong, this says where it is, and why.
pub fn unquote(quoted: &str) -> Result<Cow<'_, str>, (usize, &'static str)> {
    let mut rest = &quoted[1..quoted.len() - 1];
    let mut result = Cow::Borrowed("");
    while let Some(at) = rest.find('\\') {
        let wrong = |message| (quoted.len() - 1 - rest.len() + at, message);
        let digits = match rest.as_bytes()[at + 1] {
            b'x' => 2,
            b'u' => 4,
            b'U' => 8,
            _ => 0,
        };
        let character = match rest.as_bytes()[at + 1] {
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'f' => '\u{c}',
            byte @ (b'"' | b'\\') => byte as char,
            _ if digits == 0 => return Err(wrong("this escape doesn't exist")),
            // `from_str_radix` alone would also accept a sign.
            _ => rest
                .get(at + 2..at + 2 + digits)
                .filter(|code| !code.starts_with('+'))
                .and_then(|code| u32::from_str_radix(code, 16).ok())
                .and_then(char::from_u32)
                .ok_or(wrong("this isn't the code of a character"))?,
        };
        result.to_mut().push_str(&rest[..at]);
        result.to_mut().push(character);
        rest = &rest[at + 2 + digits..];
    }
    if result.is_empty() {
        return Ok(Cow::Borrowed(rest));
    }
    result.to_mut().push_str(rest);
    Ok(result)
}
