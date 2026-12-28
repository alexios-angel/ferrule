//! Turns tokens into the tree in [`crate::syntax`].

use crate::Error;
use crate::lexer::Token;
use crate::syntax::{File, Module, Pattern, PatternId, Patterns, Sentence, SentenceKind, Sort};
use logos::{Lexer, Logos};

/// How deep sorts may be nested. Real ones need two levels.
const MAX_SORT_DEPTH: u32 = 50;

pub(crate) struct Parser<'a> {
    /// The name of the file, for errors.
    file: String,
    lexer: Lexer<'a, Token<'a>>,
    token: Token<'a>,
    /// The byte where `token` starts.
    offset: usize,
    patterns: Patterns<'a>,
}

/// An application whose arguments are still being read.
struct Open<'a> {
    symbol: &'a str,
    sorts: Vec<Sort<'a>>,
    args: Vec<PatternId>,
    offset: usize,
}

impl<'a> Parser<'a> {
    pub(crate) fn new(file: &str, text: &'a str) -> Parser<'a> {
        let (file, lexer) = (file.to_owned(), Token::lexer(text));
        Parser { file, lexer, token: Token::End, offset: 0, patterns: Patterns::default() }
    }

    pub(crate) fn file(mut self) -> Result<File<'a>, Error> {
        self.advance()?;
        let attributes = self.attributes()?;
        let mut modules = Vec::new();
        while self.token != Token::End {
            modules.push(self.module()?);
        }
        if modules.is_empty() {
            return Err(self.expected("'module'"));
        }
        Ok(File { attributes, modules, patterns: self.patterns })
    }

    pub(crate) fn only_pattern(mut self) -> Result<(Patterns<'a>, PatternId), Error> {
        self.advance()?;
        let pattern = self.pattern()?;
        if self.token != Token::End {
            return Err(self.expected("the end of the file"));
        }
        Ok((self.patterns, pattern))
    }

    fn advance(&mut self) -> Result<Token<'a>, Error> {
        let token = self.lexer.next().unwrap_or(Ok(Token::End));
        self.offset = self.lexer.span().start;
        let token = token.map_err(|fault| match fault {
            Some((at, message)) => self.error_at(self.offset + at, message),
            None => {
                let found = self.lexer.slice().chars().next().unwrap_or_default();
                self.error(format!("unexpected character {found:?}"))
            }
        })?;
        Ok(std::mem::replace(&mut self.token, token))
    }

    fn error(&self, message: impl Into<String>) -> Error {
        self.error_at(self.offset, message)
    }

    fn error_at(&self, offset: usize, message: impl Into<String>) -> Error {
        Error::at(&self.file, self.lexer.source(), offset, message)
    }

    fn expected(&self, what: &str) -> Error {
        self.error(format!("expected {what}, found {}", self.token.describe()))
    }

    fn at(&self, punctuation: u8) -> bool {
        self.token == Token::Punctuation(punctuation)
    }

    fn eat(&mut self, punctuation: u8) -> Result<bool, Error> {
        let found = self.at(punctuation);
        if found {
            self.advance()?;
        }
        Ok(found)
    }

    fn expect(&mut self, punctuation: u8) -> Result<(), Error> {
        if self.eat(punctuation)? {
            return Ok(());
        }
        Err(self.expected(&format!("'{}'", punctuation as char)))
    }

    fn name(&mut self, what: &str) -> Result<&'a str, Error> {
        let Token::Name(name) = self.token else { return Err(self.expected(what)) };
        self.advance()?;
        Ok(name)
    }

    fn keyword(&mut self, keyword: &str) -> Result<(), Error> {
        if self.token != Token::Name(keyword) {
            return Err(self.expected(&format!("'{keyword}'")));
        }
        self.advance()?;
        Ok(())
    }

    /// Items between two marks, with commas in between.
    fn list<T>(
        &mut self,
        open: u8,
        close: u8,
        mut item: impl FnMut(&mut Self) -> Result<T, Error>,
    ) -> Result<Vec<T>, Error> {
        self.expect(open)?;
        let mut items = Vec::new();
        if self.eat(close)? {
            return Ok(items);
        }
        loop {
            items.push(item(self)?);
            if !self.eat(b',')? {
                self.expect(close)?;
                return Ok(items);
            }
        }
    }

    fn attributes(&mut self) -> Result<Vec<PatternId>, Error> {
        self.list(b'[', b']', Self::pattern)
    }

    fn module(&mut self) -> Result<Module<'a>, Error> {
        self.keyword("module")?;
        let name = self.name("the name of the module")?;
        let mut sentences = Vec::new();
        while self.token != Token::Name("endmodule") {
            sentences.push(self.sentence()?);
        }
        self.advance()?;
        Ok(Module { name, sentences, attributes: self.attributes()? })
    }

    fn sentence(&mut self) -> Result<Sentence<'a>, Error> {
        let offset = self.offset;
        let Token::Name(keyword) = self.token else {
            return Err(self.expected("a sentence or 'endmodule'"));
        };
        let hooked = keyword.starts_with("hooked-");
        let kind = match keyword {
            "import" => {
                self.advance()?;
                SentenceKind::Import(self.name("the name of a module")?)
            }
            "sort" | "hooked-sort" => {
                self.advance()?;
                let name = self.name("the name of the sort")?;
                SentenceKind::Sort { hooked, name, parameters: self.parameters()? }
            }
            "symbol" | "hooked-symbol" => self.symbol(hooked)?,
            "alias" => self.alias()?,
            "axiom" | "claim" => {
                self.advance()?;
                let parameters = self.parameters()?;
                let claim = keyword == "claim";
                SentenceKind::Axiom { claim, parameters, pattern: self.pattern()? }
            }
            _ => return Err(self.expected("a sentence or 'endmodule'")),
        };
        Ok(Sentence { kind, attributes: self.attributes()?, offset })
    }

    fn parameters(&mut self) -> Result<Vec<&'a str>, Error> {
        self.list(b'{', b'}', |parser| parser.name("a sort parameter"))
    }

    fn symbol(&mut self, hooked: bool) -> Result<SentenceKind<'a>, Error> {
        self.advance()?;
        let name = self.name("the name of the symbol")?;
        let parameters = self.parameters()?;
        let args = self.list(b'(', b')', |parser| parser.sort(0))?;
        self.expect(b':')?;
        let result = self.sort(0)?;
        Ok(SentenceKind::Symbol { hooked, name, parameters, args, result, alias: None })
    }

    fn alias(&mut self) -> Result<SentenceKind<'a>, Error> {
        let mut symbol = self.symbol(false)?;
        self.keyword("where")?;
        let left = self.pattern()?;
        if self.token != Token::Becomes {
            return Err(self.expected("':='"));
        }
        self.advance()?;
        let right = self.pattern()?;
        if let SentenceKind::Symbol { alias, .. } = &mut symbol {
            *alias = Some((left, right));
        }
        Ok(symbol)
    }

    fn sort(&mut self, depth: u32) -> Result<Sort<'a>, Error> {
        if depth > MAX_SORT_DEPTH {
            return Err(self.error("this sort is nested too deeply"));
        }
        let name = self.name("a sort")?;
        let args = if self.at(b'{') {
            Some(self.list(b'{', b'}', |parser| parser.sort(depth + 1))?)
        } else {
            None
        };
        Ok(Sort { name, args })
    }

    /// Reads a pattern of any depth. The applications around the current place are kept in `open`
    /// and not on the program's own stack, which a deep pattern would exhaust.
    fn pattern(&mut self) -> Result<PatternId, Error> {
        let mut open: Vec<Open<'a>> = Vec::new();
        loop {
            if let Some(done) = self.start_pattern(&mut open)?
                && let Some(whole) = self.close_patterns(&mut open, done)?
            {
                return Ok(whole);
            }
        }
    }

    /// Reads a pattern up to its first argument. Gives it if it is complete, and else puts it on
    /// `open`.
    fn start_pattern(&mut self, open: &mut Vec<Open<'a>>) -> Result<Option<PatternId>, Error> {
        let offset = self.offset;
        let done = match self.advance()? {
            Token::String(text) => self.patterns.add(Pattern::String(text), offset),
            Token::Name(name) if self.eat(b':')? => {
                let sort = self.sort(0)?;
                self.patterns.add(Pattern::Variable { name, sort }, offset)
            }
            Token::Name(symbol) => {
                let sorts = self.list(b'{', b'}', |parser| parser.sort(0))?;
                self.expect(b'(')?;
                let started = Open { symbol, sorts, args: Vec::new(), offset };
                if !self.eat(b')')? {
                    open.push(started);
                    return Ok(None);
                }
                self.finish(started)?
            }
            other => {
                let message = format!("expected a pattern, found {}", other.describe());
                return Err(self.error_at(offset, message));
            }
        };
        Ok(Some(done))
    }

    /// Closes every application that ends with the pattern `done`. Gives the outermost one if that
    /// was all.
    fn close_patterns(
        &mut self,
        open: &mut Vec<Open<'a>>,
        mut done: PatternId,
    ) -> Result<Option<PatternId>, Error> {
        while let Some(mut inner) = open.pop() {
            inner.args.push(done);
            if self.eat(b',')? {
                open.push(inner);
                return Ok(None);
            }
            self.expect(b')')?;
            done = self.finish(inner)?;
        }
        Ok(Some(done))
    }

    /// Adds an application whose arguments are known.
    fn finish(&mut self, open: Open<'a>) -> Result<PatternId, Error> {
        match open.symbol {
            "\\left-assoc" => self.nested(open, true),
            "\\right-assoc" => self.nested(open, false),
            _ => {
                let Open { symbol, sorts, args, offset } = open;
                Ok(self.patterns.add(Pattern::Application { symbol, sorts, args }, offset))
            }
        }
    }

    /// Writes `\left-assoc{}(f(a, b, c))` out as what it stands for: `f(f(a, b), c)`.
    fn nested(&mut self, open: Open<'a>, left: bool) -> Result<PatternId, Error> {
        let error = |message: &str| self.error_at(open.offset, message);
        let [inner] = open.args[..] else {
            return Err(error("this needs exactly one argument"));
        };
        let Pattern::Application { symbol, sorts, args } = self.patterns.get(inner).clone() else {
            return Err(error("this needs a symbol with its arguments"));
        };
        let mut rest = args.into_iter();
        let first = if left { rest.next() } else { rest.next_back() };
        let Some(mut nested) = first else {
            return Err(error("this needs a symbol with at least one argument"));
        };
        while let Some(next) = if left { rest.next() } else { rest.next_back() } {
            let args = if left { vec![nested, next] } else { vec![next, nested] };
            let pattern = Pattern::Application { symbol, sorts: sorts.clone(), args };
            nested = self.patterns.add(pattern, open.offset);
        }
        Ok(nested)
    }
}
