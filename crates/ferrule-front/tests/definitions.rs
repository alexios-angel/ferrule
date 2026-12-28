//! What the sentences of a `.k` file mean. What is wrong or not supported is refused by name, with its
//! line and column.

use ferrule_front::{Compiled, compile};
use ferrule_kore::Definition;
use proptest::prelude::*;
use proptest::sample::Index;

/// The library has a `BITS` as well. It must not be taken for the one that the file is named after.
#[test]
fn the_main_module_is_not_one_of_the_library() {
    let compile = |text| compile("bits.k", text, None).map(|_| ()).unwrap_err().to_string();
    let missing = compile("module OTHER\nendmodule");
    assert_eq!(missing, "bits.k:1:1: there is no module 'BITS': say which is the main one");
    let taken = compile("\nmodule BITS\nendmodule");
    assert_eq!(taken, "bits.k:2:1: the library has a module 'BITS' too: choose another name");
}

/// Compiles a module that starts with these lines, on line 3.
fn test_module(lines: &str) -> Result<Compiled, String> {
    let text = format!("module TEST\n  imports DOMAINS\n{lines}\nendmodule\n");
    compile("test.k", &text, None).map_err(|error| error.to_string())
}

const REFUSED: &[(&str, &str)] = &[
    ("rule 1 => 2 [cool]", "test.k:3:14: the attribute 'cool' isn't supported on a rule"),
    ("claim 1 => 2 [one-path]", "test.k:3:15: the attribute 'one-path' isn't supported on a claim"),
    ("claim 1 => 2 [concrete]", "test.k:3:15: the attribute 'concrete' isn't supported on a claim"),
    ("claim 1 +Int 2 => 3", "test.k:3:7: a claim about a function isn't supported"),
    ("claim 1 => X:Int", "test.k:3:7: the variable 'X' isn't on the left side"),
    ("claim 1 => !X:Int", "test.k:3:7: the variable '!X' isn't on the left side"),
    ("claim 1 => 2 requires ?X >Int 1", "test.k:3:7: '?X' is only for what comes after '=>'"),
    (
        "rule 1 => 2 [simplification]",
        "test.k:3:14: a simplification rule is about a call of a function",
    ),
    ("rule 1 => 2 [trusted]", "test.k:3:14: 'trusted' is only for a simplification rule"),
    (
        "rule A:Int +Int 0 => A [concrete]",
        "test.k:3:25: 'concrete' is only for a simplification rule",
    ),
    (
        "rule A:Int +Int 0 => A [simplification, priority(3)]",
        "test.k:3:41: a simplification rule can't have 'priority'",
    ),
    (
        "rule A:Int +Int 0 => A ensures A >Int 3 [simplification]",
        "test.k:3:42: 'ensures' isn't supported on a simplification rule",
    ),
    ("rule A:Int +Int 0 => A [simplification(x)]", "test.k:3:25: 'simplification' needs a number"),
    (
        "rule A:Int +Int 0 => A [simplification, concrete(B)]",
        "test.k:3:41: the variable 'B' isn't on the left side",
    ),
    ("rule 1 => 2 [priority(high)]", "test.k:3:14: 'priority' needs a number"),
    ("rule foo(1) => 2", "test.k:3:6: 'foo' isn't known here"),
    ("rule 1 => X:Foo", "test.k:3:12: unknown sort in ':Foo'"),
    ("rule 1 =>", "test.k:3:10: something is missing here"),
    ("rule 1", "test.k:3:6: a rule needs '=>'"),
    ("rule X:Int => X:Bool", "test.k:3:15: the variable 'X' has the sorts Int and Bool"),
    ("rule 1 => 2 requires 3", "test.k:3:23: something is missing here"),
    ("rule 1 => Y:Int", "test.k:3:6: the variable 'Y' isn't on the left side"),
    ("rule <foo> 1 </foo> => 2", "test.k:3:6: '<' isn't known here"),
    ("rule <k> 1 => 2 </k> <k> 3 </k>", "test.k:3:6: the cell <k> is there twice"),
    ("rule #fun(1 => 2)(1) => 3", "test.k:3:6: '#fun' isn't known here"),
    ("rule [[ 1 => 2 ]] <k> 3 </k>", "test.k:3:6: '[[' doesn't fit here"),
    ("rule 1 => \"open", "test.k:3:11: '\"' isn't known here"),
    ("rule 1 => ?X:Int", "test.k:3:6: '?X', which stands for any value, isn't supported here"),
    ("rule #system(\"ls\") => 1", "test.k:3:6: '#system' isn't known here"),
    ("syntax Int ::= f(Foo)", "test.k:3:16: unknown sort 'Foo'"),
    (
        "syntax Exp ::= a(Int) [strict(2)]",
        "test.k:3:24: 'strict' needs the numbers of arguments, from 1 to 1",
    ),
    (
        "syntax Exp ::= r\"(?<!a)b\" [token]",
        "test.k:3:16: a token that depends on the text around it isn't supported",
    ),
    (
        "syntax Exp ::= r\"[\" [token]",
        "test.k:3:16: this regular expression isn't supported: error building NFA",
    ),
    ("syntax Exp ::= r\"a\"", "test.k:3:16: a regular expression needs the attribute 'token'"),
    (
        "syntax Exp ::= \"a\" List{Int, \",\"}",
        "test.k:3:16: a list has to stand alone in its production",
    ),
    ("syntax Exp = Int", "test.k:3:1: a second name for a sort isn't supported"),
    ("syntax Exp ::= \"\\q\"", "test.k:3:17: this escape doesn't exist"),
    ("syntax Exp ::= \"q", "test.k:3:18: expected the end of the string here, found the end"),
    ("syntax Exp ::= a(Int", "test.k:4:1: expected '{' or ',' or ')' here, found 'endmodule'"),
    ("configuration <a color=1> 1 </a>", "test.k:3:24: expected a string here, found '1>'"),
    ("configuration <-> 1 </->", "test.k:3:16: '->' doesn't fit here"),
    ("configuration <a> <b color> 1 </b> </a>", "test.k:3:27: expected '=' here, found '>'"),
    (
        "syntax priority nothing > nothing",
        "test.k:3:1: no production has the name or group 'nothing'",
    ),
    (
        "syntax Exp ::= \"a\" [binder]",
        "test.k:3:21: the attribute 'binder' isn't supported on a production",
    ),
    ("context 1", "test.k:3:9: a context needs the variable HOLE exactly once"),
    ("configuration <a> 1 </a> <a> 2 </a>", "test.k:3:26: a second cell <a>"),
    ("configuration <a> 1 </b>", "test.k:3:15: the end of this cell, </a>, is missing"),
    ("configuration <a multiplicity=\"3\"> 1 </a>", "test.k:3:15: unknown multiplicity '3'"),
    (
        "configuration <a multiplicity=\"*\"> 1 </a>",
        "test.k:3:15: a cell can be in a 'Map', 'Set' or 'List', not in a Bag",
    ),
    ("configuration <a stream=\"file\"> .List </a>", "test.k:3:15: unknown stream 'file'"),
    (
        "configuration <a> 1 </a>\nconfiguration <b> 1 </b>",
        "test.k:4:15: this is the second configuration",
    ),
    (
        "syntax Exp ::= \"x\" \"y\" | Exp Exp\nrule x y x y x y => 1",
        "test.k:4:6: this can be read as 'xy_TEST_Exp' or as '___TEST_Exp_Exp_Exp'",
    ),
    ("hello", "test.k:3:1: expected a sentence, such as 'syntax' or 'rule', here, found 'hello'"),
    ("/* open", "test.k:3:1: this comment has no end"),
    ("imports NOTHING", "test.k:3:1: unknown module 'NOTHING'"),
];

#[test]
fn everything_unsupported_is_refused_by_name() {
    let mut wrong = String::new();
    for (lines, expected) in REFUSED {
        let found = match test_module(lines) {
            Ok(_) => "accepted".to_owned(),
            Err(error) => error,
        };
        if found != *expected {
            wrong.push_str(&format!("    ({lines:?}, {found:?}),\n"));
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// A little of everything that a definition can have.
const WHOLE: &str = r#"module TEST-SYNTAX
  imports DOMAINS-SYNTAX
  syntax Exp ::= Int | Id | "(" Exp ")" [bracket]
               > left: Exp "*" Exp [strict, group(product)]
               > left: Exp "+" Exp [seqstrict]
  syntax Exps ::= List{Exp, ","}
  syntax Stmt ::= Id "=" Exp ";" [strict(2)] | "print" "(" Exps ")" ";" | Stmt Stmt [right]
  syntax Word ::= r"[a-z]+!" [token, prec(2)]
  syntax priorities product > _+__TEST-SYNTAX_Exp_Exp_Exp
endmodule

module TEST
  imports TEST-SYNTAX
  imports DOMAINS
  configuration <t> <k> $PGM:Stmt </k> <env> .Map </env>
    <all> <one multiplicity="*" type="Map"> <id> 0 </id> <v> 0 </v> </one> </all> </t>
  syntax KResult ::= Int
  syntax Int ::= twice(Int) [function, total]
  rule twice(X) => X *Int 2 requires X >Int 0
  rule twice(_) => 0 [owise]
  rule <k> X:Id => V ...</k> <env>... X |-> V ...</env>
  rule <k> A:Int + B:Int => A +Int B ...</k> // sum
  rule <k> X = V:Int; => .K ...</k> <env> M => M[X <- V] </env> <id> 0 </id> <v> _ => V </v>
  rule S:Stmt T:Stmt => S ~> T [priority(60)]
  context print((HOLE:Exp, _:Exps)); /* first */
endmodule
"#;

/// The words and signs of a text, and the white space between them.
fn pieces(text: &str) -> Vec<&str> {
    let kind = |c: char| (c.is_alphanumeric(), c.is_whitespace());
    let mut pieces = Vec::new();
    let mut start = 0;
    for ((_, a), (at, b)) in text.char_indices().zip(text.char_indices().skip(1)) {
        if kind(a) != kind(b) || kind(b) == (false, false) {
            pieces.push(&text[start..at]);
            start = at;
        }
    }
    pieces.push(&text[start..]);
    pieces
}

#[test]
fn the_whole_definition_is_accepted() {
    let compiled = compile("test.k", WHOLE, None).unwrap_or_else(|error| panic!("{error}"));
    let again = compile("test.k", WHOLE, None).unwrap();
    assert!(compiled.kore() == again.kore(), "the same text gives another result");
    Definition::from_kore("whole.kore", compiled.kore()).unwrap_or_else(|error| panic!("{error}"));
    compiled.parse("program", "x = 1 + 2 * 3; print(x, 4);", None).unwrap();
}

/// Changes one word: takes it out, doubles it, puts another one there, or swaps it with the next.
fn damage(parts: &mut Vec<&str>, at: usize, other: usize, change: u8) {
    match change {
        0 => drop(parts.remove(at)),
        1 => parts.insert(at, parts[at]),
        2 => parts[at] = parts[other],
        _ => {
            let next = (at + 2).min(parts.len() - 1);
            parts.swap(at, next);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// A damaged definition gives an error or something that loads. It never crashes.
    #[test]
    fn no_definition_crashes_the_front_end(
        changes in prop::collection::vec((any::<Index>(), any::<Index>(), 0..4_u8), 1..3),
    ) {
        let mut parts = pieces(WHOLE);
        for (at, other, change) in changes {
            // The names of the modules at the start are left alone.
            let at = 10 + at.index(parts.len() - 10);
            let other = other.index(parts.len());
            damage(&mut parts, at, other, change);
        }
        let text = parts.concat();
        if let Ok(compiled) = compile("damaged.k", &text, Some("TEST")) {
            let loaded = Definition::from_kore("damaged.kore", compiled.kore());
            prop_assert!(loaded.is_ok(), "{}\n{}", loaded.err().unwrap(), text);
        }
    }

    /// Any text is a program, or it is refused.
    #[test]
    fn no_program_crashes_the_parser(
        words in prop::collection::vec(prop::sample::select(pieces("x = 1 + 2 * ( , ) ; print y")), 0..20),
        noise in any::<String>(),
    ) {
        thread_local! {
            static WHOLE_COMPILED: Compiled = compile("test.k", WHOLE, None).unwrap();
        }
        WHOLE_COMPILED.with(|compiled| {
            let _ = compiled.parse("program", &words.concat(), None);
            let _ = compiled.parse("program", &(words.join(" ") + &noise), Some("Exps"));
        });
    }
}

/// The module reads the text `x` in two ways, with one attribute on each.
fn read_twice(first: &str, second: &str) -> Result<String, String> {
    let compiled = test_module(&format!(
        "syntax Pgm ::= Id \"!\" [symbol(one){first}]\n\
         syntax Pgm ::= Id \"!\" [symbol(two){second}]"
    ))?;
    compiled.parse("program", "x !", Some("Pgm")).map_err(|error| error.to_string())
}

#[test]
fn attributes_choose_between_two_readings() {
    for (first, second, wanted) in [
        (", avoid", "", Some("two")),
        ("", ", avoid", Some("one")),
        (", prefer", "", Some("one")),
        ("", ", prefer", Some("two")),
        ("", "", None),
        (", avoid", ", avoid", None),
    ] {
        let read = read_twice(first, second);
        match wanted {
            Some(name) => assert!(read.clone().is_ok_and(|text| text.contains(name)), "{read:?}"),
            None => {
                assert!(read.clone().is_err_and(|text| text.contains("can be read as")), "{read:?}")
            }
        }
    }
}
