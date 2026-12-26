//! Cuts KORE text into tokens.

use crate::Error;
use std::borrow::Cow;

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Token<'a> {
    /// A name or keyword. A connective keeps its backslash and a set variable its `@`.
    Name(&'a str),
    String(Cow<'a, str>),
    /// One of `: { } ( ) [ ] ,`
    Punctuation(u8),
    /// `:=`
    Becomes,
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

pub(crate) struct Lexer<'a> {
    pub(crate) file: String,
    pub(crate) text: &'a str,
    at: usize,
}

impl<'a> Lexer<'a> {
    pub(crate) fn new(file: &str, text: &'a str) -> Lexer<'a> {
        Lexer { file: file.to_owned(), text, at: 0 }
    }

    pub(crate) fn error(&self, offset: usize, message: impl Into<String>) -> Error {
        Error::at(&self.file, self.text, offset, message)
    }

    /// The next token and the byte where it starts.
    pub(crate) fn next(&mut self) -> Result<(Token<'a>, usize), Error> {
        self.skip_space()?;
        let start = self.at;
        let bytes = self.text.as_bytes();
        let token = match bytes.get(start) {
            None => Token::End,
            Some(b'"') => return Ok((Token::String(self.string()?), start)),
            Some(b':') if bytes.get(start + 1) == Some(&b'=') => {
                self.at += 2;
                Token::Becomes
            }
            Some(&byte @ (b':' | b'{' | b'}' | b'(' | b')' | b'[' | b']' | b',')) => {
                self.at += 1;
                Token::Punctuation(byte)
            }
            Some(b'\\' | b'@' | b'a'..=b'z' | b'A'..=b'Z') => Token::Name(self.name()?),
            Some(_) => {
                let found = self.text[start..].chars().next().unwrap_or_default();
                return Err(self.error(start, format!("unexpected character {found:?}")));
            }
        };
        Ok((token, start))
    }

    fn skip_space(&mut self) -> Result<(), Error> {
        let bytes = self.text.as_bytes();
        loop {
            match (bytes.get(self.at), bytes.get(self.at + 1)) {
                (Some(b' ' | b'\t' | b'\n' | b'\r'), _) => self.at += 1,
                (Some(b'/'), Some(b'/')) => {
                    let rest = &self.text[self.at..];
                    self.at += rest.find('\n').unwrap_or(rest.len());
                }
                (Some(b'/'), Some(b'*')) => {
                    let start = self.at;
                    let end = self.text[start + 2..].find("*/");
                    let end = end.ok_or_else(|| self.error(start, "this comment never ends"))?;
                    self.at = start + 2 + end + 2;
                }
                _ => return Ok(()),
            }
        }
    }

    fn name(&mut self) -> Result<&'a str, Error> {
        let start = self.at;
        let rest = &self.text.as_bytes()[start..];
        let prefix = usize::from(matches!(rest[0], b'\\' | b'@'));
        if !rest.get(prefix).is_some_and(u8::is_ascii_alphabetic) {
            return Err(self.error(start, "a name has to start with a letter"));
        }
        let in_name = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'\'' | b'-');
        let length = rest[prefix..].iter().take_while(|byte| in_name(byte)).count();
        self.at += prefix + length;
        Ok(&self.text[start..self.at])
    }

    fn string(&mut self) -> Result<Cow<'a, str>, Error> {
        let start = self.at + 1;
        let mut piece = start;
        let mut result = String::new();
        self.at = start;
        loop {
            match self.text.as_bytes().get(self.at) {
                None | Some(b'\n') => return Err(self.error(start - 1, "this string never ends")),
                Some(b'"') => {
                    let last = &self.text[piece..self.at];
                    self.at += 1;
                    if piece == start {
                        return Ok(Cow::Borrowed(last));
                    }
                    result.push_str(last);
                    return Ok(Cow::Owned(result));
                }
                Some(b'\\') => {
                    result.push_str(&self.text[piece..self.at]);
                    result.push(self.escape()?);
                    piece = self.at;
                }
                Some(_) => self.at += 1,
            }
        }
    }

    /// Reads an escape such as `\n` or `\u00e9`.
    fn escape(&mut self) -> Result<char, Error> {
        let start = self.at;
        let digits = match self.text.as_bytes().get(start + 1) {
            Some(b'x') => 2,
            Some(b'u') => 4,
            Some(b'U') => 8,
            simple => {
                self.at += 2;
                return match simple {
                    Some(b'n') => Ok('\n'),
                    Some(b'r') => Ok('\r'),
                    Some(b't') => Ok('\t'),
                    Some(b'f') => Ok('\u{c}'),
                    Some(&byte @ (b'"' | b'\\')) => Ok(byte as char),
                    _ => Err(self.error(start, "this escape doesn't exist")),
                };
            }
        };
        self.at += 2 + digits;
        // `from_str_radix` alone would also accept a sign.
        let code = self.text.get(start + 2..self.at).filter(|code| !code.starts_with('+'));
        code.and_then(|code| u32::from_str_radix(code, 16).ok())
            .and_then(char::from_u32)
            .ok_or_else(|| self.error(start, "this isn't the code of a character"))
    }
}
