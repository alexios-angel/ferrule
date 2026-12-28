//! The grammar of a `.k` file.

use crate::attributes::{self, Attributes, Sentences};
use crate::outer::{
    Associativity, Block, File, Import, Item, Module, Sentence, Syntax, Text, TextKind, Written,
};
use crate::source::{Place, Problem, number, problem};
use crate::words::{Part, checked, is_name, name, placed, quoted, read, sign, string, token, word};
use chumsky::prelude::*;
use logos::Logos;

/// The words that start a sentence, which end the text of the rule before it.
const KEYWORDS: &[&str] =
    &["rule", "syntax", "context", "configuration", "claim", "endmodule", "imports", "import"];
/// What an error calls it.
const SENTENCE: &str = "a sentence, such as 'syntax' or 'rule',";

/// Reads a file.
pub(crate) fn parse(file: u32, text: &str) -> Result<File, Problem> {
    let text = without_comments(file, text)?;
    let requires = word("requires").or(word("require")).labelled("'requires'");
    let requires = placed(requires.ignore_then(string())).repeated().collect();
    let whole = requires.then(module().repeated().collect());
    let whole = whole.map(|(requires, modules)| File { requires, modules });
    read(whole, Place { file, at: 0 }, &text)
}

/// What a text consists of for somebody who looks for comments.
#[derive(Logos)]
enum Piece {
    #[regex(r#"[^"/]+|"([^"\\\n]|\\[^\n])*"|["/]"#)]
    Text,
    #[regex(r"//[^\n]*|/\*([^*]|\*+[^*/])*\*+/", allow_greedy = true)]
    Comment,
    #[token("/*")]
    OpenComment,
}

/// Replaces comments by spaces, so that every place stays what it was.
fn without_comments(file: u32, text: &str) -> Result<String, Problem> {
    let mut result = String::with_capacity(text.len());
    for (piece, span) in Piece::lexer(text).spanned() {
        match piece {
            Ok(Piece::Comment) => {
                let bytes = text[span].bytes();
                result.extend(bytes.map(|byte| if byte == b'\n' { '\n' } else { ' ' }));
            }
            Ok(Piece::OpenComment) => {
                return problem(Place { file, at: number(span.start) }, "this comment has no end");
            }
            Ok(Piece::Text) | Err(()) => result.push_str(&text[span]),
        }
    }
    Ok(result)
}

/// `module NAME ... endmodule`.
fn module<'a>() -> impl Part<'a, Module> {
    let start = word("module").ignore_then(name("the name of the module"));
    let start = placed(start.then_ignore(attributes(Sentences::Module)));
    let end = word("endmodule").labelled(SENTENCE);
    let whole = start.then(sentence().repeated().collect()).then_ignore(end);
    whole.map(|((place, name), sentences)| Module { name, place, sentences })
}

fn sentence<'a>() -> impl Part<'a, Sentence> {
    let syntax = choice((priority(), associative(), lexical(), declaration()));
    choice((import(), syntax, text())).labelled(SENTENCE)
}

/// `imports NAME`, or `imports private NAME`.
fn import<'a>() -> impl Part<'a, Sentence> {
    let public = word("public").to(true).or(word("private").to(false)).or_not();
    let import = word("imports").or(word("import")).ignore_then(public);
    placed(import.then(name("the name of a module"))).map(|(place, (public, name))| {
        Sentence::Import(Import { name, place, public: public.unwrap_or(true) })
    })
}

/// The attributes of such a sentence, if it has any.
fn attributes<'a>(on: Sentences) -> impl Part<'a, Attributes> {
    checked(attributes::list().or_not().map(Option::unwrap_or_default), move |list| list.check(on))
}

/// Everything up to the next white space, if this test allows it.
fn anything<'a>(allows: impl Fn(&str) -> bool + Copy) -> impl Part<'a, &'a str> {
    token(|character| !character.is_whitespace(), allows)
}

// Rules, and what else has a text in the syntax that the file defines.

fn text<'a>() -> impl Part<'a, Sentence> {
    let kinds = [
        ("rule", TextKind::Rule, Sentences::Rule),
        ("context", TextKind::Context, Sentences::Context),
        ("configuration", TextKind::Configuration, Sentences::Configuration),
        ("claim", TextKind::Claim, Sentences::Claim),
    ];
    choice(kinds.map(|(name, kind, on)| {
        let start = word(name).ignore_then(label().or_not());
        start.then(placed(rule())).then(attributes(on)).map(
            move |((label, (place, text)), attributes)| {
                Sentence::Text(Text { kind, place, label, text: text.to_owned(), attributes })
            },
        )
    }))
}

/// `[name]:` in front of a rule.
fn label<'a>() -> impl Part<'a, String> {
    let name = token(|c| is_name(c) || c == '.', |_| true).map(str::to_owned);
    name.delimited_by(just('['), just("]:")).padded()
}

/// The text of a rule. It ends where its attributes or the next sentence start.
fn rule<'a>() -> impl Part<'a, &'a str> {
    let next = anything(|word| KEYWORDS.contains(&word)).ignored().or(end()).rewind();
    let stop = attributes::list().ignored().then_ignore(next.clone()).or(next);
    // A string can hold a word that would end the text elsewhere.
    let plain = token(|c| !c.is_whitespace() && c != '"', |_| true);
    let part = choice((quoted().ignored(), plain.ignored(), just('"').ignored()));
    let word = stop.not().ignore_then(part.repeated().at_least(1));
    word.separated_by(token(char::is_whitespace, |_| true)).to_slice().padded()
}

// What starts with `syntax`.

/// The rest of such a sentence, with the place of the whole.
fn syntax<'a, T>(rest: impl Part<'a, T>) -> impl Part<'a, (Place, T)> {
    placed(word("syntax").ignore_then(rest))
}

/// `syntax priority a > b`.
fn priority<'a>() -> impl Part<'a, Sentence> {
    let groups = names().separated_by(sign(">")).at_least(1).collect();
    let priority = word("priority").or(word("priorities")).ignore_then(groups);
    syntax(priority).map(|(place, groups)| Sentence::Priority(place, groups))
}

/// `syntax left a b`.
fn associative<'a>() -> impl Part<'a, Sentence> {
    let associative = syntax(associativity().then(names()));
    associative.map(|(place, (kind, names))| Sentence::Associativity(place, kind, names))
}

fn associativity<'a>() -> impl Part<'a, Associativity> {
    let kinds = [
        ("left", Associativity::Left),
        ("right", Associativity::Right),
        ("non-assoc", Associativity::Not),
    ];
    choice(kinds.map(|(name, kind)| word(name).to(kind)))
}

/// The names of groups or symbols, up to `>` or the next sentence.
fn names<'a>() -> impl Part<'a, Vec<String>> {
    let name = anything(|word| word != ">" && !KEYWORDS.contains(&word)).map(str::to_owned);
    name.labelled("the name of a group").padded().repeated().at_least(1).collect()
}

/// `syntax lexical NAME = r"..."`.
fn lexical<'a>() -> impl Part<'a, Sentence> {
    let name = word("lexical").ignore_then(name("a name")).then_ignore(sign("="));
    let lexical = syntax(name.then(regex()));
    lexical.map(|(_, (name, regex))| Sentence::Lexical { name, regex })
}

/// `syntax Exp ::= Int | Exp "+" Exp`, or `syntax Exp` alone.
fn declaration<'a>() -> impl Part<'a, Sentence> {
    let sort_only = parameters().or_not().then(sort()).then(attributes(Sentences::Sort));
    let mark = |mark| token(|c| c == ':' || c == '=', move |found| found == mark);
    let mark = |wanted| mark(wanted).labelled("'::='").padded();
    let blocks = mark("::=").ignore_then(block().separated_by(sign(">")).at_least(1).collect());
    let second_name = mark("=").ignore_then(sort());
    let whole = syntax(sort_only.then(blocks.or_not()).then(second_name.or_not()));
    let whole = checked(whole, |(place, (_, second_name))| match second_name {
        Some(_) => problem(*place, "a second name for a sort isn't supported"),
        None => Ok(()),
    });
    whole.map(|(place, ((((parameters, sort), attributes), blocks), _))| {
        Sentence::Syntax(Syntax {
            place,
            parameters: parameters.unwrap_or_default(),
            sort,
            attributes,
            blocks: blocks.unwrap_or_default(),
        })
    })
}

/// `{A, B}`, names that stand for sorts or widths.
fn parameters<'a>() -> impl Part<'a, Vec<String>> {
    name("a name").separated_by(just(',')).at_least(1).collect().delimited_by(sign("{"), sign("}"))
}

/// A sort such as `Exp` or `MInt{8}`.
fn sort<'a>() -> impl Part<'a, String> {
    let name = token(is_name, |name| !KEYWORDS.contains(&name)).labelled("a sort").padded();
    name.then(parameters().or_not()).map(|(name, parameters)| match parameters {
        Some(parameters) => format!("{name}{{{}}}", parameters.join(",")),
        None => name.to_owned(),
    })
}

/// Productions that bind equally tight, such as `left: Exp "*" Exp | Exp "/" Exp`.
fn block<'a>() -> impl Part<'a, Block> {
    // The word alone can be the start of a production.
    let associativity = associativity().then_ignore(sign(":")).or_not();
    let block = associativity.then(production().separated_by(sign("|")).at_least(1).collect());
    let block = block.labelled("a production");
    block.map(|(associativity, productions)| Block { associativity, productions })
}

fn production<'a>() -> impl Part<'a, Written> {
    let terminal = string().map(Item::Terminal);
    let item = choice((terminal, regex().map(Item::Regex), nonterminal())).map(|item| vec![item]);
    let items = call().or(item).labelled("a string or a sort");
    let items = items.repeated().at_least(1).collect::<Vec<_>>();
    let production = placed(items.then(attributes(Sentences::Production)));
    production.labelled("a production").map(|(place, (items, attributes))| Written {
        place,
        items: items.concat(),
        attributes,
    })
}

/// `r"[a-z]+"`.
fn regex<'a>() -> impl Part<'a, String> {
    just('r').ignore_then(string())
}

/// `name(Sort, Sort)`, which is short for `"name" "(" Sort "," Sort ")"`.
fn call<'a>() -> impl Part<'a, Vec<Item>> {
    let terminal = |text: &str| Item::Terminal(text.to_owned());
    let name = token(|c| is_name(c) || c == ':' || c == '.', |_| true).or_not();
    let args = nonterminal().separated_by(sign(",")).collect::<Vec<_>>().padded();
    name.then(args.delimited_by(just('('), sign(")"))).map(move |(name, args)| {
        let start = name.into_iter().chain(["("]).map(terminal);
        let args = args.into_iter().flat_map(|arg| [terminal(","), arg]).skip(1);
        start.chain(args).chain([terminal(")")]).collect()
    })
}

/// `Exp`, `name: Exp` or `List{Exp, ","}`.
fn nonterminal<'a>() -> impl Part<'a, Item> {
    let nonempty = word("List").to(false).or(word("NeList").to(true));
    let inside = sort().then_ignore(sign(",")).then(string());
    let list = nonempty.then(inside.delimited_by(sign("{"), sign("}")));
    let list =
        list.map(|(nonempty, (element, separator))| Item::List { element, separator, nonempty });
    let named = token(is_name, |_| true).then(just(':')).then(just(':').not());
    list.or(named.or_not().ignore_then(sort()).map(Item::Sort)).labelled("a sort")
}
