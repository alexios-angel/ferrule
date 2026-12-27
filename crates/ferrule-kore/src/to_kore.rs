//! Prints terms as KORE, and reads them back.

use crate::Error;
use crate::definition::{Definition, Role, SortKind};
use crate::from_kore::Converter;
use crate::printer::write_string;
use crate::syntax::parse_pattern;
use ferrule_term::{SortId, Store, SymbolId, TermId, View};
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
        unknown_is_value: bool,
    ) -> Result<TermId, Error> {
        let (patterns, root) = parse_pattern(file, text)?;
        let mut converter = Converter {
            definition: self,
            store,
            patterns: &patterns,
            replaced: HashMap::new(),
            unknown_is_value,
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
    Application(SymbolId, Vec<TermId>),
    Text(&'static str),
}

/// Plans to print items with commas in between, and then `close`.
fn push_list(pending: &mut Vec<Work>, items: Vec<Work>, close: &'static str) {
    pending.push(Work::Text(close));
    for (index, item) in items.into_iter().enumerate().rev() {
        pending.push(item);
        if index > 0 {
            pending.push(Work::Text(", "));
        }
    }
}

impl Display for Printed<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let sort = self.definition.sort_of(self.store, self.term);
        let mut pending = vec![Work::Term(self.term, sort)];
        while let Some(work) = pending.pop() {
            match work {
                Work::Text(text) => f.write_str(text)?,
                Work::Application(symbol, args) => {
                    self.application(f, symbol, &args, &mut pending)?;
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
            write!(f, "inj{{{}, {}}}(", name(sort), name(wanted))?;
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
            push_list(pending, args.collect(), ")");
            return write!(f, "\\and{{{}}}(", self.definition.sort(sort).name);
        }
        let args = args.iter().zip(&symbol.args).map(|(&arg, &sort)| Work::Term(arg, sort));
        push_list(pending, args.collect(), ")");
        write!(f, "{}(", symbol.name)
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
            write!(f, "\\dv{{{sort_name}}}(")?;
            write_string(f, text)?;
            f.write_str(")")
        };
        match self.store.view(term) {
            View::App { symbol, args } => self.application(f, symbol, args, pending),
            View::Bool(value) => literal(f, &value.to_string()),
            View::Int(value) => literal(f, &value.to_big().to_string()),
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

    fn collection(
        &self,
        f: &mut Formatter,
        term: TermId,
        sort: SortId,
        pending: &mut Vec<Work>,
    ) -> fmt::Result {
        let (SortKind::List(symbols) | SortKind::Set(symbols) | SortKind::Map(symbols)) =
            self.definition.sort(sort).kind
        else {
            unreachable!("a collection has the sort of a collection")
        };
        let mut elements: Vec<Vec<TermId>> = match self.store.view(term) {
            View::Set(set) => self.store.items(set).into_iter().map(|item| vec![item]).collect(),
            View::Map(map) => {
                self.store.entries(map).into_iter().map(|(key, value)| vec![key, value]).collect()
            }
            View::List { items, .. } => items.iter().map(|&item| vec![item]).collect(),
            _ => unreachable!("the caller has checked it"),
        };
        if !matches!(self.store.view(term), View::List { .. }) {
            // People look things up in a printed map.
            elements.sort_by(|a, b| self.store.compare(a[0], b[0]));
        }
        let mut elements: Vec<Work> =
            elements.into_iter().map(|args| Work::Application(symbols.element, args)).collect();
        match elements.len() {
            0 => self.application(f, symbols.unit, &[], pending),
            1 => {
                pending.append(&mut elements);
                Ok(())
            }
            _ => {
                push_list(pending, elements, "))");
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
