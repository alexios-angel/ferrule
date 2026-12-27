//! Turns KORE patterns into terms.

use crate::definition::{Definition, Role, SortKind};
use crate::syntax::{Pattern, PatternId, Patterns, Sort as WrittenSort};
use ferrule_term::{SortId, Store, SymbolId, TermId, View};
use num_bigint::BigInt;
use std::collections::HashMap;
use std::fmt::Write;

/// A pattern that can't become a term, and why.
pub(crate) type Problem = (PatternId, String);

/// A pattern as a term.
#[derive(Clone, Copy)]
pub(crate) struct Converted {
    pub(crate) term: TermId,
    pub(crate) sort: SortId,
    /// Whether nothing inside is still to be computed or matched.
    is_value: bool,
}

pub(crate) struct Converter<'d, 'p, 'a> {
    pub(crate) definition: &'d Definition,
    pub(crate) store: &'d mut Store,
    pub(crate) patterns: &'p Patterns<'a>,
    /// Variables that stand for something else.
    pub(crate) replaced: HashMap<&'a str, Converted>,
    /// In an input, a variable is a value that nobody knows. In a rule, it is still to be matched.
    pub(crate) is_input: bool,
}

impl<'a> Converter<'_, '_, 'a> {
    /// Converts a pattern of any depth, the innermost parts first.
    pub(crate) fn convert(&mut self, root: PatternId) -> Result<Converted, Problem> {
        let mut order = vec![root];
        let mut next = 0;
        while let Some(&id) = order.get(next) {
            if let Pattern::Application { args, .. } = self.patterns.get(id) {
                order.extend_from_slice(args);
            }
            next += 1;
        }
        let mut done = HashMap::with_capacity(order.len());
        for &id in order.iter().rev() {
            let converted = self.node(id, &done).map_err(|message| (id, message))?;
            done.extend(converted.map(|converted| (id, converted)));
        }
        done.remove(&root).ok_or_else(|| (root, "a string isn't a term".to_owned()))
    }

    /// The variables that an attribute such as `concrete{}(VarX:SortInt{})` names, if it is there.
    pub(crate) fn variables(
        &mut self,
        names: Option<&[PatternId]>,
    ) -> Result<Option<Vec<TermId>>, Problem> {
        let Some(names) = names else { return Ok(None) };
        names.iter().map(|&id| Ok(self.convert(id)?.term)).collect::<Result<_, _>>().map(Some)
    }

    /// Converts one pattern whose arguments are done. The string in `\dv` isn't a term itself.
    fn node(
        &mut self,
        id: PatternId,
        done: &HashMap<PatternId, Converted>,
    ) -> Result<Option<Converted>, String> {
        let (symbol, sorts, args) = match self.patterns.get(id) {
            Pattern::String(_) => return Ok(None),
            Pattern::Variable { name, sort } => return self.variable(name, sort).map(Some),
            Pattern::Application { symbol, sorts, args } => (*symbol, sorts, &args[..]),
        };
        if symbol == "\\dv" {
            return self.literal(sorts, args).map(Some);
        }
        let args: Option<Vec<Converted>> = args.iter().map(|arg| done.get(arg).copied()).collect();
        let args = args.ok_or("a string can only stand in '\\dv'")?;
        match symbol {
            "inj" => self.injection(sorts, &args),
            "\\and" => self.both(&args),
            _ if symbol.starts_with('\\') => Err(format!("'{symbol}' isn't supported here")),
            _ => self.application(self.definition.resolve_symbol(symbol, sorts)?, &args),
        }
        .map(Some)
    }

    fn variable(&mut self, name: &'a str, sort: &WrittenSort) -> Result<Converted, String> {
        let sort = self.definition.resolve_sort(sort)?;
        if let Some(&converted) = self.replaced.get(name) {
            return Ok(converted);
        }
        let width = match self.definition.sort(sort).kind {
            SortKind::Bits(width) => width,
            _ => 0,
        };
        let term = self.store.unknown(sort, name, width);
        Ok(Converted { term, sort, is_value: self.is_input })
    }

    fn literal(&mut self, sorts: &[WrittenSort], args: &[PatternId]) -> Result<Converted, String> {
        let ([sort], [text]) = (sorts, args) else {
            return Err("'\\dv' needs one sort and one string".to_owned());
        };
        let Pattern::String(text) = self.patterns.get(*text) else {
            return Err("'\\dv' needs a string".to_owned());
        };
        let sort = self.definition.resolve_sort(sort)?;
        let term = self.definition.literal(self.store, sort, text)?;
        Ok(Converted { term, sort, is_value: true })
    }

    /// `inj{A, B}(x)` says that `x`, of the sort `A`, is used as a `B`. A term knows its own sort,
    /// so the term is just `x`.
    fn injection(&self, sorts: &[WrittenSort], args: &[Converted]) -> Result<Converted, String> {
        let ([small, large], [arg]) = (sorts, args) else {
            return Err("'inj' needs two sorts and one argument".to_owned());
        };
        let small = self.definition.resolve_sort(small)?;
        let large = self.definition.resolve_sort(large)?;
        self.expect_sort(arg.sort, small)?;
        self.expect_sort(small, large)?;
        Ok(*arg)
    }

    /// `\and` of a pattern and a variable, which `#as` becomes.
    fn both(&mut self, args: &[Converted]) -> Result<Converted, String> {
        let [pattern, variable] = args else {
            return Err("'\\and' needs two arguments here".to_owned());
        };
        let both = self.definition.both;
        let term = self.store.app(both, &[pattern.term, variable.term]);
        Ok(Converted { term, sort: variable.sort, is_value: false })
    }

    fn application(&mut self, symbol: SymbolId, args: &[Converted]) -> Result<Converted, String> {
        let declared = self.definition.symbol(symbol);
        if args.len() != declared.args.len() {
            let (name, wanted, found) = (&declared.name, declared.args.len(), args.len());
            return Err(format!("{name} needs {wanted} arguments, not {found}"));
        }
        for (arg, &sort) in args.iter().zip(&declared.args) {
            self.expect_sort(arg.sort, sort)?;
        }
        let sort = declared.result;
        let is_value = args.iter().all(|arg| arg.is_value);
        let terms: Vec<TermId> = args.iter().map(|arg| arg.term).collect();
        if self.is_input {
            let term = self.definition.application(self.store, symbol, &terms)?;
            return Ok(Converted { term, sort, is_value });
        }
        // A key that is there twice only matters when the rule is applied.
        if is_value && let Ok(Some(term)) = self.definition.collection(self.store, symbol, &terms) {
            return Ok(Converted { term, sort, is_value });
        }
        let is_value = is_value && declared.role == Role::Constructor;
        Ok(Converted { term: self.store.app(symbol, &terms), sort, is_value })
    }

    fn expect_sort(&self, found: SortId, wanted: SortId) -> Result<(), String> {
        if self.definition.is_subsort(found, wanted) {
            return Ok(());
        }
        let name = |sort| &self.definition.sort(sort).name;
        Err(format!("expected a {}, found a {}", name(wanted), name(found)))
    }
}

/// Two lists, sets or maps as one, if both are known.
fn put_together(
    store: &mut Store,
    sort: SortId,
    a: TermId,
    b: TermId,
) -> Result<Option<TermId>, String> {
    match (store.view(a), store.view(b)) {
        (View::List { items: a, .. }, View::List { items: b, .. }) => {
            let items = [a, b].concat();
            Ok(Some(store.list(sort, &items)))
        }
        (View::Set(a), View::Set(b)) => Ok(Some(store.union(a, b))),
        (View::Map(a), View::Map(b)) => match store.join(a, b) {
            None => Err("a key appears twice in this map".to_owned()),
            joined => Ok(joined),
        },
        _ => Ok(None),
    }
}

impl Definition {
    /// A symbol applied to arguments, which have to fit it. The parts of a list, a set or a map are
    /// put together at once, whichever way they are written. A map can't have the same key twice.
    pub fn application(
        &self,
        store: &mut Store,
        symbol: SymbolId,
        args: &[TermId],
    ) -> Result<TermId, String> {
        let collection = self.collection(store, symbol, args)?;
        Ok(collection.unwrap_or_else(|| store.app(symbol, args)))
    }

    /// The list, set or map that this makes, if it makes one and its parts are known.
    fn collection(
        &self,
        store: &mut Store,
        symbol: SymbolId,
        args: &[TermId],
    ) -> Result<Option<TermId>, String> {
        let sort = self.symbol(symbol).result;
        let kind = self.sort(sort).kind;
        let Some(symbols) = kind.collection() else { return Ok(None) };
        if symbol == symbols.concat {
            return put_together(store, sort, args[0], args[1]);
        }
        if ![symbols.unit, symbols.element].contains(&symbol) {
            return Ok(None);
        }
        let empty = match kind {
            SortKind::List(_) => return Ok(Some(store.list(sort, args))),
            SortKind::Set(_) => store.empty_set(sort),
            _ => store.empty_map(sort),
        };
        Ok(Some(match (store.view(empty), args) {
            (View::Set(set), &[item]) => store.insert_item(set, item),
            (View::Map(map), &[key, value]) => store.insert_entry(map, key, value),
            _ => empty,
        }))
    }

    /// The sort that is written like this.
    pub(crate) fn resolve_sort(&self, sort: &WrittenSort) -> Result<SortId, String> {
        let name = sort.to_string();
        self.find_sort(&name).ok_or_else(|| format!("there is no sort {name}"))
    }

    /// The symbol that is written like this.
    pub(crate) fn resolve_symbol(
        &self,
        symbol: &str,
        sorts: &[WrittenSort],
    ) -> Result<SymbolId, String> {
        let mut name = format!("{symbol}{{");
        for (index, sort) in sorts.iter().enumerate() {
            let comma = if index > 0 { ", " } else { "" };
            write!(name, "{comma}{sort}").expect("text can always be written to a string");
        }
        name.push('}');
        self.find_symbol(&name).ok_or_else(|| format!("there is no symbol {name}"))
    }

    /// The value that is written as `text` in this sort.
    pub(crate) fn literal(
        &self,
        store: &mut Store,
        sort: SortId,
        text: &str,
    ) -> Result<TermId, String> {
        let wrong = || format!("{text:?} isn't a {}", self.sort(sort).name);
        match self.sort(sort).kind {
            SortKind::Words => Ok(store.token(sort, text)),
            SortKind::Bool => text.parse().map(TermId::from_bool).map_err(|_| wrong()),
            SortKind::Int => {
                let value: BigInt = text.parse().map_err(|_| wrong())?;
                Ok(store.int(&value))
            }
            // K writes the width too, as in `5p8`.
            SortKind::Bits(width) => {
                let number = match text.split_once('p') {
                    Some((number, written)) if written == width.to_string() => number,
                    Some(_) => return Err(wrong()),
                    None => text,
                };
                let value: BigInt = number.parse().map_err(|_| wrong())?;
                Ok(store.wrap(width, &value))
            }
            SortKind::AnyBits => {
                let (number, width) = text.split_once('p').ok_or_else(wrong)?;
                let value: BigInt = number.parse().map_err(|_| wrong())?;
                let width = width.parse().ok().filter(|&width| width > 0).ok_or_else(wrong)?;
                Ok(store.wrap(width, &value))
            }
            SortKind::String => Ok(store.string(text)),
            SortKind::Bytes => {
                let bytes: Result<Vec<u8>, _> = text.chars().map(u8::try_from).collect();
                Ok(store.bytes(&bytes.map_err(|_| wrong())?))
            }
            SortKind::Plain | SortKind::List(_) | SortKind::Set(_) | SortKind::Map(_) => {
                Err(wrong())
            }
        }
    }
}
