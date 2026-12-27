//! Cells with `stream="stdin"` or `stream="stdout"`. They are lists: the input stands in a buffer at
//! the end of the one, and the other collects the output in a buffer at its start.
//!
//! Ferrule never opens a file. The input is given as text, and the output is read from the cell.

use crate::cells::CellId;
use crate::language::{Language, SortId};
use crate::rule::Rule;
use crate::term::{Side, Term};

/// The rules that take values out of the input. `CELL` is the name of the cell.
const STDIN: &str = r#"
  rule <CELL> (ListItem(#parseInput("String", D:String)) => ListItem(S)) ListItem(#buffer(S:String => "")) ...</CELL>
    requires findChar(S, D, 0) =/=Int -1 [label(STDIN-STREAM.stdinParseString)]
  rule <CELL> (ListItem(#parseInput("Int", D:String)) => ListItem(String2Int(substrString(S, 0, findChar(S, D, 0)))))
      ListItem(#buffer(S:String => substrString(S, findChar(S, D, 0) +Int 1, lengthString(S)))) ...</CELL>
    requires findChar(S, D, 0) =/=Int -1 andBool lengthString(S) >Int 1 [label(STDIN-STREAM.stdinParseInt)]
  rule <CELL> ListItem(#parseInput(Kind:String, D:String)) ListItem(#buffer(S:String => substrString(S, 1, lengthString(S)))) ...</CELL>
    requires findChar(S, D, 0) =/=Int -1 andBool Kind =/=String "String" andBool lengthString(S) <=Int 1
    [label(STDIN-STREAM.stdinTrim)]
"#;

/// The rules that move values into the output.
const STDOUT: &str = r#"
  rule <CELL> ListItem(#ostream(_)) ListItem(_) ListItem(#buffer(B:String => B +String S)) (ListItem(S:String) => .List) ...</CELL>
    [label(STDOUT-STREAM.stdoutBufferString), priority(25)]
  rule <CELL> ListItem(#ostream(_)) ListItem(_) ListItem(#buffer(B:String => B +String Int2String(I))) (ListItem(I:Int) => .List) ...</CELL>
    [label(STDOUT-STREAM.stdoutBufferInt), priority(25)]
  rule <CELL> ListItem(#ostream(_)) ListItem(_) ListItem(#buffer(B:String => B +String Float2String(F))) (ListItem(F:Float) => .List) ...</CELL>
    [label(STDOUT-STREAM.stdoutBufferFloat), priority(25)]
"#;

/// What separates two values in the input.
const DELIMITERS: &str = r#"" \n\t\r""#;

/// What such a cell holds at the start, and the rules that belong to it.
pub(crate) fn stream(kind: &str, cell: &str) -> Option<(&'static str, String)> {
    let (initial, rules) = match kind {
        "stdin" => {
            ("ListItem(#buffer($STDIN:String)) ListItem($IO:String) ListItem(#istream(0))", STDIN)
        }
        "stdout" => (r#"ListItem(#ostream(1)) ListItem($IO:String) ListItem(#buffer(""))"#, STDOUT),
        "stderr" => (r#"ListItem(#ostream(2)) ListItem($IO:String) ListItem(#buffer(""))"#, STDOUT),
        _ => return None,
    };
    Some((initial, rules.replace("CELL", cell)))
}

/// For a rule that takes a value from the input: the rule that asks for one if only the buffer is
/// left.
pub(crate) fn request(language: &Language, stdin: CellId, rule: &Rule) -> Option<Rule> {
    let body = rule.body.clone().side(Side::Left);
    let mut sort = None;
    body.visit(&mut |term| match term {
        Term::Cell(cell, _, inside) if *cell == stdin => sort = first_item(language, inside),
        _ => {}
    });
    let content = asked(language, language.sort_name(sort?))?;
    let body = replace_content(body, stdin, &content);
    Some(Rule { body, ..rule.clone() })
}

/// What asks for a value of a sort: `ListItem(#buffer(_))` gets a `#parseInput` in front of it.
fn asked(language: &Language, sort: &str) -> Option<Term> {
    let apply = |name: &str, args| {
        let symbol = language.find_symbol(name).expect("the library is always there");
        Term::Apply(symbol, SortId::K, args)
    };
    let string = language.find_sort("String")?;
    let kept = vec![Term::Variable("Buffer".into(), string)];
    let buffer = apply("ListItem", vec![apply("#buffer(_)_K-IO_Stream_K", kept)]);
    let texts = [format!("\"{sort}\""), DELIMITERS.to_owned()];
    let texts = texts.map(|text| Term::Token(string, text)).to_vec();
    let parse = apply("#parseInput(_,_)_K-IO_Stream_String_String", texts);
    let both = vec![apply("ListItem", vec![parse]), buffer.clone()];
    Some(Term::rewrite(buffer, apply("_List_", both)))
}

fn replace_content(term: Term, cell: CellId, content: &Term) -> Term {
    match term {
        Term::Cell(id, _, _) if id == cell => {
            Term::Cell(id, [false, true], Box::new(content.clone()))
        }
        other => other.map(&mut |part| replace_content(part, cell, content)),
    }
}

/// The sort of the variable in the first `ListItem(X)` of a list.
fn first_item(language: &Language, list: &Term) -> Option<SortId> {
    let Term::Apply(symbol, _, args) = list else { return None };
    match (&language.symbol(*symbol).name[..], &args[..]) {
        ("_List_", [first, _]) => first_item(language, first),
        ("ListItem", [Term::Variable(_, sort)]) => Some(*sort),
        _ => None,
    }
}
