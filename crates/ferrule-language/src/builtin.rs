//! The definitions that come with Ferrule.

use crate::Error;
use ferrule_front::{Compiled, compile_with};
use std::ffi::OsStr;
use std::io;
use std::path::Path;

const LANGUAGES: &str = include_str!("../../../definitions/languages.k");
const TARGET: &str = include_str!("../../../definitions/target.k");

/// Every file, by the name with which others require it.
const FILES: [(&str, &str); 8] = [
    ("observe.k", include_str!("../../../definitions/observe.k")),
    ("pcode.k", include_str!("../../../definitions/pcode.k")),
    ("tree.k", include_str!("../../../definitions/tree.k")),
    ("tree-programs.k", include_str!("../../../definitions/tree-programs.k")),
    ("tree-syntax.k", include_str!("../../../definitions/tree-syntax.k")),
    ("tree-values.k", include_str!("../../../definitions/tree-values.k")),
    ("languages.k", LANGUAGES),
    ("target.k", TARGET),
];

/// Compiles the text of a `.k` file. `read` gives the files that it requires. One that isn't there
/// can be one of those that come with Ferrule, such as `observe.k`.
pub fn compile(
    file: &str,
    text: &str,
    main: Option<&str>,
    read: impl Fn(&str) -> io::Result<String>,
) -> Result<Compiled, Error> {
    let read = |path: &str| {
        let name = Path::new(path).file_name().and_then(OsStr::to_str).unwrap_or_default();
        read(path).or_else(|error| find(name).map(str::to_owned).ok_or(error))
    };
    Ok(compile_with(file, text, main, read)?)
}

fn find(file: &str) -> Option<&'static str> {
    FILES.iter().find(|(name, _)| *name == file).map(|(_, text)| *text)
}

/// What such a definition has to know about the programs.
#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
    /// The language of a tree, which is the name of a column in `definitions/languages.k`.
    pub language: Option<&'a str>,
    /// The order of the bytes in memory: `"little"` or `"big"`.
    pub endian: &'a str,
    /// The size of an address in bytes: 2, 4 or 8.
    pub pointer_size: u32,
    /// What the processor of p-code does if it divides by zero, or the smallest number by -1:
    /// `"traps"`, or `"zero"` if it gives 0 and the smallest number.
    pub division: Option<&'a str>,
    /// `"smallest"` if a float that is too large for an integer gives the smallest one in p-code.
    pub conversion: Option<&'a str>,
}

impl Default for Target<'_> {
    fn default() -> Self {
        Target {
            language: None,
            endian: "little",
            pointer_size: 8,
            division: None,
            conversion: None,
        }
    }
}

/// Compiles `"pcode"` or `"tree"`, the definitions that come with Ferrule.
pub fn builtin(name: &str, target: &Target) -> Result<Compiled, Error> {
    check(name, target).map_err(Error::Option)?;
    let target = module(target).map_err(Error::Option)?;
    let read = |file: &str| {
        let own = (file == "target.k").then(|| target.clone());
        own.ok_or(io::Error::from(io::ErrorKind::NotFound))
    };
    let file = format!("{name}.k");
    compile(&file, find(&file).expect("this is one of the files"), None, read)
}

/// Whether there is such a definition, and whether these options are for it.
fn check(name: &str, target: &Target) -> Result<(), String> {
    if !["pcode", "tree"].contains(&name) {
        return Err(format!("no definition is called {name:?}, only \"pcode\" and \"tree\""));
    }
    if (name == "tree") != target.language.is_some() {
        return Err("the tree needs a language=, and p-code has none".to_owned());
    }
    let machine = [("division", target.division), ("conversion", target.conversion)];
    match machine.iter().find(|(_, value)| name == "tree" && value.is_some()) {
        Some((option, _)) => {
            Err(format!("the language says what happens then, so {option}= is for p-code"))
        }
        None => Ok(()),
    }
}

/// The languages of the tree. Each has a column in the table.
fn languages() -> Vec<&'static str> {
    let columns = LANGUAGES.split("rule column(\"").skip(1);
    columns.filter_map(|column| Some(column.split_once('"')?.0)).collect()
}

/// The module `TARGET`, which is a file of its own only for somebody who reads the others.
fn module(target: &Target) -> Result<String, String> {
    let language = one_of("language", target.language.unwrap_or("c"), &languages())?;
    let big_endian = one_of("endian", target.endian, &["little", "big"])? == "big";
    let division = optional("division", target.division, &["traps", "zero"])?;
    let conversion = optional("conversion", target.conversion, &["smallest"])?;
    let size = target.pointer_size;
    if ![2, 4, 8].contains(&size) {
        return Err(format!("pointer_size={size} should be 2, 4 or 8"));
    }
    let values = [
        ("rule bigEndian => false", format!("rule bigEndian => {big_endian}")),
        ("rule addressWidth => 64", format!("rule addressWidth => {}", 8 * size)),
        ("rule division => \"\"", format!("rule division => {division:?}")),
        ("rule conversion => \"\"", format!("rule conversion => {conversion:?}")),
        ("rule language => \"c\"", format!("rule language => {language:?}")),
    ];
    let mut text = TARGET.to_owned();
    for (default, value) in values {
        assert!(text.contains(default), "target.k has the rule {default}");
        text = text.replace(default, &value);
    }
    Ok(text)
}

/// Without a value, the module says that nothing is known.
fn optional<'a>(argument: &str, value: Option<&'a str>, known: &[&str]) -> Result<&'a str, String> {
    value.map_or(Ok(""), |value| one_of(argument, value, known))
}

fn one_of<'a>(argument: &str, value: &'a str, known: &[&str]) -> Result<&'a str, String> {
    if known.contains(&value) {
        return Ok(value);
    }
    Err(format!("{argument}={value:?} should be one of {}", known.join(", ")))
}
