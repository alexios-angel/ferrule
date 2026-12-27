//! The outer syntax of a `.k` file: modules, `syntax` declarations and rules. The text of a rule
//! stays as it is here, because the syntax in it is the one that the file defines.

use crate::attributes::{Attributes, Sentences};
use crate::source::{Place, Problem, number, problem};

/// A module as it is written.
pub(crate) struct Module {
    pub(crate) name: String,
    pub(crate) place: Place,
    pub(crate) imports: Vec<Import>,
    pub(crate) sentences: Vec<Sentence>,
}

pub(crate) struct Import {
    pub(crate) name: String,
    pub(crate) place: Place,
    /// Whoever imports this module sees nothing of a private import.
    pub(crate) public: bool,
}

pub(crate) enum Sentence {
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
#[derive(Default)]
pub(crate) struct File {
    pub(crate) requires: Vec<(Place, String)>,
    pub(crate) modules: Vec<Module>,
}

/// The words that end the text of a rule.
const KEYWORDS: &[&str] =
    &["rule", "syntax", "context", "configuration", "claim", "endmodule", "imports", "import"];

pub(crate) fn parse(file: u32, text: &str) -> Result<File, Problem> {
    Parser { file, text: &without_comments(file, text)?, at: 0 }.file()
}

/// Replaces comments by spaces, so that every place stays what it was.
fn without_comments(file: u32, text: &str) -> Result<String, Problem> {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['"', '/']) {
        result.push_str(&rest[..at]);
        rest = &rest[at..];
        let length = if rest.starts_with('"') {
            let length = string_length(rest).unwrap_or(1);
            result.push_str(&rest[..length]);
            length
        } else if rest.starts_with("//") {
            blank(&mut result, &rest[..rest.find('\n').unwrap_or(rest.len())])
        } else if let Some(comment) = rest.strip_prefix("/*") {
            let place = Place { file, at: number(text.len() - rest.len()) };
            let end = comment.find("*/").ok_or((place, "this comment has no end".to_owned()))?;
            blank(&mut result, &rest[..end + 4])
        } else {
            result.push('/');
            1
        };
        rest = &rest[length..];
    }
    Ok(result + rest)
}

fn blank(result: &mut String, comment: &str) -> usize {
    result.extend(comment.bytes().map(|byte| if byte == b'\n' { '\n' } else { ' ' }));
    comment.len()
}

/// The length of the string that the text starts with, both quotes included. It ends in its line.
pub(crate) fn string_length(text: &str) -> Option<usize> {
    let mut escaped = false;
    for (at, character) in text.char_indices().skip(1) {
        match character {
            '\n' => return None,
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return Some(at + 1),
            _ => {}
        }
    }
    None
}

/// The text between the quotes of a string, with its escapes replaced.
pub(crate) fn unquote(quoted: &str) -> Result<String, String> {
    let mut characters = quoted[1..quoted.len() - 1].chars();
    let mut result = String::new();
    while let Some(character) = characters.next() {
        if character != '\\' {
            result.push(character);
            continue;
        }
        let escape = characters.next().unwrap_or('\\');
        let digits = match escape {
            'n' => "\n",
            't' => "\t",
            'r' => "\r",
            'f' => "\x0c",
            '"' => "\"",
            '\\' => "\\",
            'x' | 'u' | 'U' => "",
            _ => return Err(format!("unknown escape '\\{escape}' in a string")),
        };
        result.push_str(digits);
        if digits.is_empty() {
            let count = [('x', 2), ('u', 4), ('U', 8)].iter().find(|(name, _)| *name == escape);
            let code: String = characters.by_ref().take(count.map_or(0, |&(_, n)| n)).collect();
            let number = u32::from_str_radix(&code, 16).ok().and_then(char::from_u32);
            result.push(number.ok_or(format!("'{code}' isn't the number of a character"))?);
        }
    }
    Ok(result)
}

struct Parser<'t> {
    file: u32,
    text: &'t str,
    at: usize,
}

impl<'t> Parser<'t> {
    fn place(&self) -> Place {
        Place { file: self.file, at: number(self.at) }
    }

    fn rest(&self) -> &'t str {
        &self.text[self.at..]
    }

    fn skip_space(&mut self) {
        self.at = self.text.len() - self.rest().trim_start().len();
    }

    fn expected<T>(&self, what: &str) -> Result<T, Problem> {
        let next: String =
            self.rest().chars().take_while(|c| !c.is_whitespace()).take(20).collect();
        let found = if next.is_empty() { "the end".to_owned() } else { format!("'{next}'") };
        problem(self.place(), format!("expected {what} here, found {found}"))
    }

    /// Goes past this text if it comes next.
    fn eat(&mut self, wanted: &str) -> bool {
        self.skip_space();
        let found = self.rest().starts_with(wanted);
        self.at += if found { wanted.len() } else { 0 };
        found
    }

    fn expect(&mut self, wanted: &str) -> Result<(), Problem> {
        if self.eat(wanted) { Ok(()) } else { self.expected(&format!("'{wanted}'")) }
    }

    /// The word that comes next, of the characters that the test allows.
    fn peek(&mut self, allowed: impl Fn(char) -> bool) -> &'t str {
        self.skip_space();
        let rest = self.rest();
        &rest[..rest.find(|c| !allowed(c)).unwrap_or(rest.len())]
    }

    fn eat_word(&mut self, wanted: &str) -> bool {
        let found = self.peek(|c| c.is_ascii_alphanumeric() || c == '-') == wanted;
        self.at += if found { wanted.len() } else { 0 };
        found
    }

    fn name(&mut self, what: &str) -> Result<String, Problem> {
        let name = self.peek(is_name);
        if name.is_empty() {
            return self.expected(what);
        }
        self.at += name.len();
        Ok(name.to_owned())
    }

    /// A string between quotes.
    fn string(&mut self) -> Result<String, Problem> {
        self.skip_space();
        let place = self.place();
        let length = self.rest().starts_with('"').then(|| string_length(self.rest())).flatten();
        let Some(length) = length else { return self.expected("a string") };
        let quoted = &self.rest()[..length];
        self.at += length;
        unquote(quoted).map_err(|message| (place, message))
    }

    fn file(mut self) -> Result<File, Problem> {
        let mut file = File::default();
        loop {
            self.skip_space();
            let place = self.place();
            if self.eat_word("requires") || self.eat_word("require") {
                file.requires.push((place, self.string()?));
            } else if self.eat_word("module") {
                file.modules.push(self.module(place)?);
            } else if self.rest().is_empty() {
                return Ok(file);
            } else {
                return self.expected("'module' or 'requires'");
            }
        }
    }

    fn module(&mut self, place: Place) -> Result<Module, Problem> {
        let name = self.name("the name of the module")?;
        self.attributes(Sentences::Module)?;
        let mut module = Module { name, place, imports: Vec::new(), sentences: Vec::new() };
        loop {
            self.skip_space();
            let place = self.place();
            if self.eat_word("endmodule") {
                return Ok(module);
            } else if self.eat_word("imports") || self.eat_word("import") {
                let private = self.eat_word("private");
                let public = !private && (self.eat_word("public") || true);
                let name = self.name("the name of a module")?;
                module.imports.push(Import { name, place, public });
            } else if self.eat_word("syntax") {
                module.sentences.push(self.syntax(place)?);
            } else {
                module.sentences.push(Sentence::Text(self.text_sentence()?));
            }
        }
    }

    fn text_sentence(&mut self) -> Result<Text, Problem> {
        let kind = if self.eat_word("rule") {
            TextKind::Rule
        } else if self.eat_word("context") {
            TextKind::Context
        } else if self.eat_word("configuration") {
            TextKind::Configuration
        } else if self.eat_word("claim") {
            TextKind::Claim
        } else {
            return self.expected("a sentence, such as 'syntax' or 'rule',");
        };
        self.skip_space();
        let label = self.label();
        self.skip_space();
        let place = self.place();
        let text = self.up_to_keyword();
        let (length, attributes) = trailing_attributes(place, text, kind)?;
        self.at += text.len();
        Ok(Text { kind, place, label, text: text[..length].trim_end().to_owned(), attributes })
    }

    /// `[name]:` in front of a rule.
    fn label(&mut self) -> Option<String> {
        let inside = self.rest().strip_prefix('[')?;
        let (name, _) = inside.split_once("]:")?;
        if !name.chars().all(|c| is_name(c) || c == '.') {
            return None;
        }
        self.at += name.len() + 3;
        Some(name.to_owned())
    }

    /// The text up to the next word that starts a sentence. A string can hold such a word.
    fn up_to_keyword(&self) -> &'t str {
        let rest = self.rest();
        let mut at = 0;
        let mut after_space = false;
        while let Some(character) = rest[at..].chars().next() {
            let word = rest[at..].split(char::is_whitespace).next().unwrap_or_default();
            if after_space && KEYWORDS.contains(&word) {
                break;
            }
            after_space = character.is_whitespace();
            let string = (character == '"').then(|| string_length(&rest[at..])).flatten();
            at += string.unwrap_or(character.len_utf8());
        }
        &rest[..at]
    }

    fn attributes(&mut self, on: Sentences) -> Result<Attributes, Problem> {
        self.skip_space();
        if !self.rest().starts_with('[') {
            return Ok(Attributes::default());
        }
        let place = self.place();
        let Some((length, list)) = Attributes::parse(place, self.rest()) else {
            return self.expected("attributes");
        };
        self.at += length;
        list.check(on)?;
        Ok(list)
    }

    fn syntax(&mut self, place: Place) -> Result<Sentence, Problem> {
        if self.eat_word("priority") || self.eat_word("priorities") {
            let mut groups = vec![self.names()?];
            while self.eat(">") {
                groups.push(self.names()?);
            }
            return Ok(Sentence::Priority(place, groups));
        }
        if let Some(associativity) = self.associativity() {
            return Ok(Sentence::Associativity(place, associativity, self.names()?));
        }
        if self.eat_word("lexical") {
            let name = self.name("a name")?;
            self.expect("=")?;
            self.expect("r")?;
            return Ok(Sentence::Lexical { name, regex: self.string()? });
        }
        let parameters = if self.eat("{") { self.parameters()? } else { Vec::new() };
        let sort = self.sort()?;
        let attributes = self.attributes(Sentences::Sort)?;
        let mut blocks = Vec::new();
        if self.eat("::=") {
            blocks.push(self.block()?);
            while self.eat(">") {
                blocks.push(self.block()?);
            }
        } else if self.eat("=") {
            return problem(place, "a second name for a sort isn't supported");
        }
        Ok(Sentence::Syntax(Syntax { place, parameters, sort, attributes, blocks }))
    }

    fn associativity(&mut self) -> Option<Associativity> {
        let words = [
            ("left", Associativity::Left),
            ("right", Associativity::Right),
            ("non-assoc", Associativity::Not),
        ];
        words.into_iter().find(|(word, _)| self.eat_word(word)).map(|(_, found)| found)
    }

    /// The names of groups or symbols, up to `>` or the next sentence.
    fn names(&mut self) -> Result<Vec<String>, Problem> {
        let mut names = Vec::new();
        loop {
            let word = self.peek(|c| !c.is_whitespace());
            if word.is_empty() || word == ">" || KEYWORDS.contains(&word) {
                break;
            }
            self.at += word.len();
            names.push(word.to_owned());
        }
        if names.is_empty() { self.expected("the name of a group") } else { Ok(names) }
    }

    /// The rest of a list of names after `{`.
    fn parameters(&mut self) -> Result<Vec<String>, Problem> {
        let mut names = vec![self.name("a name")?];
        while self.eat(",") {
            names.push(self.name("a name")?);
        }
        self.expect("}")?;
        Ok(names)
    }

    /// A sort such as `Exp` or `MInt{8}`.
    fn sort(&mut self) -> Result<String, Problem> {
        let name = self.name("a sort")?;
        if !self.rest().starts_with('{') {
            return Ok(name);
        }
        self.at += 1;
        Ok(format!("{name}{{{}}}", self.parameters()?.join(",")))
    }

    fn block(&mut self) -> Result<Block, Problem> {
        let start = self.at;
        // `left:` in front of a block. The word alone can be the start of a production.
        let mut associativity = self.associativity();
        if associativity.is_some() && !self.eat(":") {
            self.at = start;
            associativity = None;
        }
        let mut productions = vec![self.production()?];
        while self.eat("|") {
            productions.push(self.production()?);
        }
        Ok(Block { associativity, productions })
    }

    fn production(&mut self) -> Result<Written, Problem> {
        self.skip_space();
        let place = self.place();
        let mut items = Vec::new();
        loop {
            let next = self.peek(|c| !c.is_whitespace());
            if next.starts_with('"') {
                items.push(Item::Terminal(self.string()?));
            } else if next.starts_with("r\"") {
                self.at += 1;
                items.push(Item::Regex(self.string()?));
            } else if next.starts_with('(') || self.is_call() {
                self.call(&mut items)?;
            } else if next.starts_with(|c: char| is_name(c) || c == '#')
                && !KEYWORDS.contains(&next)
            {
                items.push(self.nonterminal()?);
            } else {
                break;
            }
        }
        if items.is_empty() {
            return self.expected("a production");
        }
        Ok(Written { place, items, attributes: self.attributes(Sentences::Production)? })
    }

    /// Whether `name(` comes next, which is short for `"name" "("`.
    fn is_call(&mut self) -> bool {
        let name = self.peek(is_call_name);
        !name.is_empty() && self.rest()[name.len()..].starts_with('(')
    }

    /// `name(Sort, Sort)`.
    fn call(&mut self, items: &mut Vec<Item>) -> Result<(), Problem> {
        let name = self.peek(is_call_name);
        self.at += name.len();
        if !name.is_empty() {
            items.push(Item::Terminal(name.to_owned()));
        }
        self.expect("(")?;
        items.push(Item::Terminal("(".to_owned()));
        if !self.eat(")") {
            items.push(self.nonterminal()?);
            while self.eat(",") {
                items.push(Item::Terminal(",".to_owned()));
                items.push(self.nonterminal()?);
            }
            self.expect(")")?;
        }
        items.push(Item::Terminal(")".to_owned()));
        Ok(())
    }

    /// `Exp`, `name: Exp` or `List{Exp, ","}`.
    fn nonterminal(&mut self) -> Result<Item, Problem> {
        for (word, nonempty) in [("NeList{", true), ("List{", false)] {
            if self.eat(word) {
                let element = self.sort()?;
                self.expect(",")?;
                let separator = self.string()?;
                self.expect("}")?;
                return Ok(Item::List { element, separator, nonempty });
            }
        }
        let sort = self.sort()?;
        let is_named = self.rest().starts_with(':') && !self.rest().starts_with("::");
        if is_named {
            self.at += 1;
            return Ok(Item::Sort(self.sort()?));
        }
        Ok(Item::Sort(sort))
    }
}

fn is_name(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '-' || character == '_' || character == '#'
}

fn is_call_name(character: char) -> bool {
    is_name(character) || character == ':' || character == '.'
}

/// Splits the attributes off the end of a rule. Gives the length of what is before them.
fn trailing_attributes(
    place: Place,
    text: &str,
    kind: TextKind,
) -> Result<(usize, Attributes), Problem> {
    let trimmed = text.trim_end();
    if !trimmed.ends_with(']') {
        return Ok((text.len(), Attributes::default()));
    }
    // The attributes themselves can hold a `[`, so the first bracket that works is the one.
    let brackets = trimmed.match_indices('[').map(|(at, _)| at);
    let mut lists = brackets.filter(|&at| trimmed[..at].ends_with(char::is_whitespace));
    let list = lists.find_map(|at| {
        let (length, list) = Attributes::parse(place.after(at), &trimmed[at..])?;
        (at + length == trimmed.len()).then_some((at, list))
    });
    let Some((at, list)) = list else { return Ok((text.len(), Attributes::default())) };
    list.check(Sentences::of(kind))?;
    Ok((at, list))
}
