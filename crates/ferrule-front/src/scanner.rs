//! Cuts a text into tokens. The longest one wins, then the one with the highest precedence.

use logos::Logos;
use regex_automata::hybrid::dfa::{Cache, DFA};
use regex_automata::nfa::thompson;
use regex_automata::util::syntax;
use regex_automata::{Anchored, Input, MatchKind};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct TokenId(pub(crate) u32);

/// A piece of the text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Token {
    pub(crate) kind: TokenId,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

struct Pattern {
    precedence: i32,
    automaton: DFA,
}

#[derive(Default)]
pub(crate) struct Scanner {
    terminals: HashMap<String, TokenId>,
    regexes: HashMap<String, TokenId>,
    patterns: Vec<(TokenId, Pattern)>,
    /// What the automata of these patterns have found out about their states.
    caches: Mutex<Vec<Cache>>,
    longest: usize,
    count: u32,
}

impl Scanner {
    fn next_id(&mut self) -> TokenId {
        self.count += 1;
        TokenId(self.count - 1)
    }

    pub(crate) fn terminal(&mut self, text: &str) -> TokenId {
        if let Some(&token) = self.terminals.get(text) {
            return token;
        }
        let token = self.next_id();
        self.longest = self.longest.max(text.len());
        self.terminals.insert(text.to_owned(), token);
        token
    }

    pub(crate) fn regex(&mut self, regex: &str, precedence: i32) -> Result<TokenId, String> {
        if let Some(&token) = self.regexes.get(regex) {
            return Ok(token);
        }
        if ["(?<", "(?!", "(?="].iter().any(|look| regex.contains(look)) {
            return Err("a token that depends on the text around it isn't supported".to_owned());
        }
        // A leftmost match would prefer the first alternative, and the longest one is wanted.
        let automaton = DFA::builder()
            .configure(DFA::config().match_kind(MatchKind::All))
            .syntax(syntax::Config::new().unicode(true).utf8(true))
            .thompson(thompson::Config::new().utf8(true))
            .build(regex)
            .map_err(|error| format!("this regular expression isn't supported: {error}"))?;
        let caches = self.caches.get_mut().unwrap_or_else(PoisonError::into_inner);
        caches.push(automaton.create_cache());
        let token = self.next_id();
        self.patterns.push((token, Pattern { precedence, automaton }));
        self.regexes.insert(regex.to_owned(), token);
        Ok(token)
    }

    /// The tokens of a text, or the place of the first character that starts none.
    pub(crate) fn scan(&self, text: &str) -> Result<Vec<Token>, usize> {
        let mut caches = self.caches.lock().unwrap_or_else(PoisonError::into_inner);
        let mut tokens = Vec::new();
        let mut at = skip(text, 0);
        while at < text.len() {
            let (kind, end) = self.token(text, at, &mut caches).ok_or(at)?;
            tokens.push(Token { kind, start: at, end });
            at = skip(text, end);
        }
        Ok(tokens)
    }

    fn token(&self, text: &str, at: usize, caches: &mut [Cache]) -> Option<(TokenId, usize)> {
        let rest = &text[at..];
        let ends =
            (1..=self.longest.min(rest.len())).rev().filter(|&end| rest.is_char_boundary(end));
        // Of two that are equally long, a terminal is preferred to a regular expression, unless
        // that has a precedence above 9.
        let terminal =
            ends.filter_map(|end| Some(((end, 9), *self.terminals.get(&rest[..end])?))).next();
        let regexes = self.patterns.iter().zip(caches).filter_map(|((token, pattern), cache)| {
            let input = Input::new(rest).anchored(Anchored::Yes);
            let found = pattern.automaton.try_search_fwd(cache, &input);
            let end = found.ok()??.offset();
            (end > 0).then_some(((end, pattern.precedence), *token))
        });
        let best = terminal.into_iter().chain(regexes);
        best.reduce(|a, b| if b.0 > a.0 { b } else { a }).map(|((end, _), token)| (token, at + end))
    }
}

/// Space and comments, which every language has in K if it doesn't say otherwise.
#[derive(Logos)]
#[logos(skip(r"[ \t\n\r]+|//[^\n]*|/\*([^*]|\*+[^*/])*\*+/", allow_greedy = true))]
enum Space {}

/// Goes past space and comments.
fn skip(text: &str, at: usize) -> usize {
    let mut lexer = Space::lexer(&text[at..]);
    // The first piece that is something else starts where they end.
    lexer.next().map_or(text.len(), |_| at + lexer.span().start)
}
