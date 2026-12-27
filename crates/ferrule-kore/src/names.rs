//! The names that K gives to symbols in KORE, such as `Lbl'Unds'Map'Unds'` for `_Map_`.

/// How each character that KORE doesn't allow in a name is written between quotes.
const CODES: &[(&str, char)] = &[
    ("And-", '&'),
    ("Apos", '\''),
    ("BQuo", '`'),
    ("Bang", '!'),
    ("Bash", '\\'),
    ("Coln", ':'),
    ("Comm", ','),
    ("Dolr", '$'),
    ("Eqls", '='),
    ("Hash", '#'),
    ("LBra", '{'),
    ("LPar", '('),
    ("LSqB", '['),
    ("Perc", '%'),
    ("Pipe", '|'),
    ("Plus", '+'),
    ("Ques", '?'),
    ("Quot", '"'),
    ("RBra", '}'),
    ("RPar", ')'),
    ("RSqB", ']'),
    ("SCln", ';'),
    ("Slsh", '/'),
    ("Spce", ' '),
    ("Star", '*'),
    ("Stop", '.'),
    ("Tild", '~'),
    ("Unds", '_'),
    ("Xor-", '^'),
    ("-GT-", '>'),
    ("-LT-", '<'),
    ("Kywd", ' '),
];

/// The name of a symbol as its author would recognise it, with the sorts that fill its parameters,
/// if it has any. Anything that isn't in the table stays as it is.
pub fn readable(name: &str) -> String {
    let name = name.strip_prefix("Lbl").unwrap_or(name);
    let (name, sorts) = name.split_at(name.find('{').unwrap_or(name.len()));
    let mut result = String::new();
    // Every second piece was between quotes.
    for (index, piece) in name.split('\'').enumerate() {
        if index % 2 == 0 {
            result.push_str(piece);
            continue;
        }
        let codes = piece.as_bytes().chunks(4).map(|code| {
            CODES.iter().find(|(known, _)| known.as_bytes() == code).map(|(_, character)| character)
        });
        match codes.collect::<Option<String>>() {
            Some(text) => result.push_str(&text),
            None => result.push_str(&format!("'{piece}'")),
        }
    }
    result.truncate(result.trim_end().len());
    result + &readable_sort(sorts)
}

/// Writes a name so that KORE allows it. It is the opposite of [`readable`], without the `Lbl`.
pub fn encode(name: &str) -> String {
    let mut result = String::new();
    let mut is_quoted = false;
    for character in name.chars() {
        let code = CODES.iter().find(|(_, known)| *known == character).map(|(code, _)| *code);
        if code.is_some() != is_quoted {
            result.push('\'');
            is_quoted = !is_quoted;
        }
        match code {
            Some(code) => result.push_str(code),
            None => result.push(character),
        }
    }
    if is_quoted { result + "'" } else { result }
}

/// The name of a sort as its author would recognise it, such as `MInt{8}` for `SortMInt{Sort8{}}`.
pub fn readable_sort(name: &str) -> String {
    let name = name.replace("{}", "");
    let words = name.split_inclusive(['{', ' ']);
    words.map(|word| word.strip_prefix("Sort").unwrap_or(word)).collect()
}

#[cfg(test)]
mod tests {
    use super::{encode, readable, readable_sort};

    #[test]
    fn names_become_readable() {
        assert_eq!(readable("Lbl'Unds'Map'Unds'"), "_Map_");
        assert_eq!(readable("Lbl'UndsPipe'-'-GT-Unds'"), "_|->_");
        assert_eq!(readable("Lbl'-LT-'T'-GT-'"), "<T>");
        assert_eq!(readable("symbol'Kywd'"), "symbol");
        assert_eq!(readable("UNIQUE'Unds'ID"), "UNIQUE_ID");
        assert_eq!(readable("Lbl'Wat?'x"), "'Wat?'x");
        assert_eq!(readable("Lbl'UndsPlus'Int'Unds'{}"), "_+Int_");
        assert_eq!(readable("LblroundMInt{Sort8{}, Sort16{}}"), "roundMInt{8, 16}");
        assert_eq!(encode("_|->_"), "'UndsPipe'-'-GT-Unds'");
        assert_eq!(encode("<T>"), "'-LT-'T'-GT-'");
        assert_eq!(readable(&encode("_&&_ {x}.y")), "_&&_ {x}.y");
        assert_eq!(readable_sort("SortKItem{}"), "KItem");
        assert_eq!(readable_sort("SortMInt{Sort8{}}"), "MInt{8}");
    }
}
