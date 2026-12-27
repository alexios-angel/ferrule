//! Prints terms as KORE, and reads them back.

use crate::Error;
use crate::definition::{Definition, Role};
use crate::from_kore::Converter;
use crate::printer::write_string;
use crate::syntax::parse_pattern;
use ferrule_term::{Int, SortId, Store, SymbolId, TermId, View};
use std::collections::HashMap;
use std::fmt::{self, Display, Formatter};

impl Definition {
    /// Reads a term. Functions inside are not computed.
    pub fn parse_term(&self, store: &mut Store, file: &str, text: &str) -> Result<TermId, Error> {
        self.read(store, file, text, true)
    }

    fn read(
        &self,
        store: &mut Store,
        file: &str,
        text: &str,
        is_input: bool,
    ) -> Result<TermId, Error> {
        let (patterns, root) = parse_pattern(file, text)?;
        let mut converter = Converter {
            definition: self,
            store,
            patterns: &patterns,
            replaced: HashMap::new(),
            is_input,
        };
        match converter.convert(root) {
            Ok(converted) => Ok(converted.term),
            Err((id, message)) => Err(Error::at(file, text, patterns.offset(id), message)),
        }
    }

    /// The term as KORE text.
    pub fn print<'d>(&'d self, store: &'d Store, term: TermId) -> impl Display + 'd {
        Printed { definition: self, store, term }
    }
}

struct Printed<'d> {
    definition: &'d Definition,
    store: &'d Store,
    term: TermId,
}

/// What is still to be printed.
enum Work {
    /// A term where one of this sort is expected.
    Term(TermId, SortId),
    /// An item of a list or a set, or a key and its value.
    Element(SymbolId, TermId, Option<TermId>),
    Text(&'static str),
}

/// Plans to print items with commas in between, and then `close`.
fn push_list<I>(pending: &mut Vec<Work>, items: I, close: &'static str)
where
    I: DoubleEndedIterator<Item = Work> + ExactSizeIterator,
{
    pending.push(Work::Text(close));
    for (index, item) in items.enumerate().rev() {
        pending.push(item);
        if index > 0 {
            pending.push(Work::Text(", "));
        }
    }
}

/// Writes texts one after the other. `write!` can do that too, but takes longer for each of them.
fn write_all(f: &mut Formatter, parts: &[&str]) -> fmt::Result {
    parts.iter().try_for_each(|part| f.write_str(part))
}

impl Display for Printed<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let sort = self.definition.sort_of(self.store, self.term);
        let mut pending = vec![Work::Term(self.term, sort)];
        while let Some(work) = pending.pop() {
            match work {
                Work::Text(text) => f.write_str(text)?,
                Work::Element(symbol, item, None) => {
                    self.application(f, symbol, &[item], &mut pending)?;
                }
                Work::Element(symbol, key, Some(value)) => {
                    self.application(f, symbol, &[key, value], &mut pending)?;
                }
                Work::Term(term, wanted) => self.injected(f, term, wanted, &mut pending)?,
            }
        }
        Ok(())
    }
}

impl Printed<'_> {
    /// Prints a term where a perhaps larger sort is expected.
    fn injected(
        &self,
        f: &mut Formatter,
        term: TermId,
        wanted: SortId,
        pending: &mut Vec<Work>,
    ) -> fmt::Result {
        let sort = self.definition.sort_of(self.store, term);
        if sort != wanted {
            let name = |sort| &self.definition.sort(sort).name;
            write_all(f, &["inj{", name(sort), ", ", name(wanted), "}("])?;
            pending.push(Work::Text(")"));
        }
        self.term(f, term, sort, pending)
    }

    fn application(
        &self,
        f: &mut Formatter,
        symbol: SymbolId,
        args: &[TermId],
        pending: &mut Vec<Work>,
    ) -> fmt::Result {
        let symbol = self.definition.symbol(symbol);
        if symbol.role == Role::Both {
            let sort = self.definition.sort_of(self.store, args[1]);
            let args = args.iter().map(|&arg| Work::Term(arg, sort));
            push_list(pending, args, ")");
            return write!(f, "\\and{{{}}}(", self.definition.sort(sort).name);
        }
        let args = args.iter().zip(&symbol.args).map(|(&arg, &sort)| Work::Term(arg, sort));
        push_list(pending, args, ")");
        write_all(f, &[&symbol.name, "("])
    }

    fn term(
        &self,
        f: &mut Formatter,
        term: TermId,
        sort: SortId,
        pending: &mut Vec<Work>,
    ) -> fmt::Result {
        let sort_name = &self.definition.sort(sort).name;
        let literal = |f: &mut Formatter, text: &str| {
            write_all(f, &["\\dv{", sort_name, "}("])?;
            write_string(f, text)?;
            f.write_str(")")
        };
        match self.store.view(term) {
            View::App { symbol, args } => self.application(f, symbol, args, pending),
            View::Bool(value) => literal(f, &value.to_string()),
            View::Int(Int::Small(value)) => literal(f, &value.to_string()),
            View::Int(Int::Big(value)) => literal(f, &value.to_string()),
            View::Bits(value) => literal(f, &format!("{}p{}", value.unsigned(), value.width)),
            View::String(value) => literal(f, value),
            View::Bytes(bytes) => {
                literal(f, &bytes.iter().map(|&byte| char::from(byte)).collect::<String>())
            }
            View::Token { text, .. } => literal(f, self.text(text)),
            View::Unknown { name, .. } => write!(f, "{}:{sort_name}", self.text(name)),
            View::List { .. } | View::Set(_) | View::Map(_) => {
                self.collection(f, term, sort, pending)
            }
        }
    }

    fn text(&self, term: TermId) -> &str {
        match self.store.view(term) {
            View::String(text) => text,
            _ => unreachable!("words and names are strings"),
        }
    }

    /// Sorts entries by their keys, or items.
    fn sort(&self, elements: &mut [(TermId, Option<TermId>)]) {
        // The memory of a program has many numbers as keys, and looking up each one once is enough.
        let number = |&(key, _): &_| match self.store.view(key) {
            View::Int(Int::Small(value)) => Some(value),
            _ => None,
        };
        if elements.iter().all(|element| number(element).is_some()) {
            elements.sort_by_cached_key(number);
        } else {
            elements.sort_by(|a, b| self.store.compare(a.0, b.0));
        }
    }

    fn collection(
        &self,
        f: &mut Formatter,
        term: TermId,
        sort: SortId,
        pending: &mut Vec<Work>,
    ) -> fmt::Result {
        let symbols = self.definition.sort(sort).kind.collection();
        let symbols = symbols.expect("a collection has the sort of a collection");
        let mut elements: Vec<(TermId, Option<TermId>)> = match self.store.view(term) {
            View::Set(set) => self.store.items(set).into_iter().map(|item| (item, None)).collect(),
            View::Map(map) => {
                let entries = self.store.entries(map).into_iter();
                entries.map(|(key, value)| (key, Some(value))).collect()
            }
            View::List { items, .. } => items.iter().map(|&item| (item, None)).collect(),
            _ => unreachable!("the caller has checked it"),
        };
        if !matches!(self.store.view(term), View::List { .. }) {
            // People look things up in a printed map.
            self.sort(&mut elements);
        }
        let element = |&(item, value): &_| Work::Element(symbols.element, item, value);
        match &elements[..] {
            [] => self.application(f, symbols.unit, &[], pending),
            [only] => {
                pending.push(element(only));
                Ok(())
            }
            _ => {
                push_list(pending, elements.iter().map(element), "))");
                write!(f, "\\left-assoc{{}}({}(", self.definition.symbol(symbols.concat).name)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::definition::Rule;
    use std::path::Path;
    use std::sync::Arc;

    /// The map from each of these integers to 0, in this order.
    fn map_text(keys: &[&str]) -> String {
        let int = |value: &str| {
            format!("inj{{SortInt{{}}, SortKItem{{}}}}(\\dv{{SortInt{{}}}}(\"{value}\"))")
        };
        let entry =
            |key: &&str| format!("Lbl'UndsPipe'-'-GT-Unds'{{}}({}, {})", int(key), int("0"));
        let entries: Vec<String> = keys.iter().map(entry).collect();
        format!("\\left-assoc{{}}(Lbl'Unds'Map'Unds'{{}}({}))", entries.join(", "))
    }

    #[test]
    fn a_map_is_printed_in_the_order_of_its_keys() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/k/imp/definition.kore");
        let text = std::fs::read_to_string(file).unwrap();
        let definition = Definition::from_kore("imp", &text).unwrap();
        let store = &mut Store::above(Arc::clone(&definition.store));
        let large = "36893488147419103232";
        let maps = [
            (vec!["10", "-7", "2"], vec!["-7", "2", "10"]),
            (vec![large, "10", "-7"], vec!["-7", "10", large]),
        ];
        for (keys, sorted) in maps {
            let map = definition.parse_term(store, "map", &map_text(&keys)).unwrap();
            assert_eq!(definition.print(store, map).to_string(), map_text(&sorted));
        }
    }

    /// Both sides of a rule are read as parts of a rule again, so nothing may change.
    #[test]
    fn the_sides_of_every_rule_read_back_as_themselves() {
        for language in ["imp", "simple", "kool", "builtins"] {
            let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/k").join(language);
            let text = std::fs::read_to_string(folder.join("definition.kore")).unwrap();
            let definition = Definition::from_kore(language, &text).unwrap();
            let store = &mut Store::above(Arc::clone(&definition.store));
            let sides = |rule: &Rule| [rule.left, rule.right, rule.requires];
            for side in definition.rules.iter().flat_map(sides) {
                let text = definition.print(store, side).to_string();
                let read = definition.read(store, "printed", &text, false);
                let read = read.unwrap_or_else(|error| panic!("{language}: {error}\n{text}"));
                assert!(read == side, "{language}: {text}");
            }
        }
    }
}
