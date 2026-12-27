//! The definitions that come with Ferrule.

/// Every file, by the name with which others require it.
const FILES: [(&str, &str); 4] = [
    ("observe.k", include_str!("../../../definitions/observe.k")),
    ("pcode.k", include_str!("../../../definitions/pcode.k")),
    ("tree.k", include_str!("../../../definitions/tree.k")),
    ("languages.k", include_str!("../../../definitions/languages.k")),
];

const LANGUAGES: [&str; 6] = ["c", "c-wrapv", "cpp", "rust", "java", "javascript"];

/// What a definition is asked for.
pub(crate) struct Target<'a> {
    pub language: Option<&'a str>,
    pub endian: &'a str,
    pub pointer_size: u32,
    pub division: Option<&'a str>,
    pub conversion: Option<&'a str>,
}

/// The files of a definition, the main one first.
pub(crate) fn files(name: &str, target: &Target) -> Result<Vec<(String, String)>, String> {
    let main = match name {
        "pcode" => "pcode.k",
        "tree" => "tree.k",
        _ => return Err(format!("no definition is called {name:?}, only \"pcode\" and \"tree\"")),
    };
    if (name == "tree") != target.language.is_some() {
        return Err("the tree needs a language=, and p-code has none".to_owned());
    }
    let machine = [("division", target.division), ("conversion", target.conversion)];
    if name == "tree"
        && let Some((argument, _)) = machine.iter().find(|(_, value)| value.is_some())
    {
        return Err(format!("the language says what happens then, so {argument}= is for p-code"));
    }
    let mut files: Vec<_> =
        FILES.iter().map(|&(name, text)| (name.to_owned(), text.to_owned())).collect();
    files.push(("target.k".to_owned(), module(target)?));
    files.sort_by_key(|(name, _)| name != main);
    Ok(files)
}

/// The module `TARGET`, which is a file of its own only for somebody who reads the others.
fn module(target: &Target) -> Result<String, String> {
    let language = one_of("language", target.language.unwrap_or("c"), &LANGUAGES)?;
    let big_endian = one_of("endian", target.endian, &["little", "big"])? == "big";
    let division = target.division.map(|division| one_of("division", division, &["traps", "zero"]));
    let division = division.transpose()?.unwrap_or_default();
    let conversion = target.conversion.map(|kind| one_of("conversion", kind, &["smallest"]));
    let conversion = conversion.transpose()?.unwrap_or_default();
    let address_width = match target.pointer_size {
        size @ (2 | 4 | 8) => size * 8,
        size => return Err(format!("pointer_size={size} should be 2, 4 or 8")),
    };
    let values = [
        ("rule bigEndian => false", format!("rule bigEndian => {big_endian}")),
        ("rule addressWidth => 64", format!("rule addressWidth => {address_width}")),
        ("rule division => \"\"", format!("rule division => {division:?}")),
        ("rule conversion => \"\"", format!("rule conversion => {conversion:?}")),
        ("rule language => \"c\"", format!("rule language => {language:?}")),
    ];
    let mut text = include_str!("../../../definitions/target.k").to_owned();
    for (default, value) in values {
        assert!(text.contains(default), "target.k has the rule {default}");
        text = text.replace(default, &value);
    }
    Ok(text)
}

fn one_of<'a>(argument: &str, value: &'a str, known: &[&str]) -> Result<&'a str, String> {
    if known.contains(&value) {
        return Ok(value);
    }
    Err(format!("{argument}={value:?} should be one of {}", known.join(", ")))
}
