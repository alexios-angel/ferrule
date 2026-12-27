//! Writes terms in the syntax of their language, for people to read.

use crate::cells::Count;
use crate::language::{Kind, Part, ProductionId, SortId, SymbolId};
use crate::program::Compiled;
use crate::source::number;
use ferrule_kore::{Definition, quote, readable, readable_sort};
use ferrule_term::{Store, TermId, View};
use std::collections::HashMap;

/// A collection that is longer than this gets a line for each item.
const WIDTH: usize = 80;

/// How to write what a symbol makes.
#[derive(Clone, Copy)]
enum Shape {
    Production(ProductionId),
    /// `a, b, c`, by its number among the lists.
    List(usize),
    /// Nothing at all, such as the end of a list.
    Nothing,
    Cell,
    /// One of several cells. What finds it is in the cell as well.
    CellItem,
}

/// What the symbols of a language look like.
#[derive(Default)]
pub(crate) struct Shapes(HashMap<SymbolId, Shape>);

impl Shapes {
    pub(crate) fn new(compiled: &Compiled) -> Shapes {
        let mut shapes = HashMap::new();
        let productions = &compiled.language.productions;
        for (index, production) in productions.iter().enumerate() {
            if let Kind::Symbol(symbol) = production.kind {
                let shape = Shape::Production(ProductionId(number(index)));
                shapes.entry(symbol).or_insert(shape);
            }
        }
        let mut lists = Vec::new();
        for (index, list) in compiled.language.lists.iter().enumerate() {
            lists.extend([(list.cons, Shape::List(index)), (list.empty, Shape::Nothing)]);
        }
        for (production, shape) in lists {
            if let Kind::Symbol(symbol) = compiled.language.production(production).kind {
                shapes.insert(symbol, shape);
            }
        }
        for cell in &compiled.cells.list {
            shapes.insert(cell.symbol, Shape::Cell);
            shapes.extend(cell.missing.map(|symbol| (symbol, Shape::Nothing)));
            if let Count::Many(collection) = cell.count {
                shapes.insert(collection.item, Shape::CellItem);
                shapes.insert(collection.unit, Shape::Nothing);
            }
        }
        Shapes(shapes)
    }
}

/// A part of the text, and the production that it was written with.
struct Shown {
    text: String,
    production: Option<ProductionId>,
}

impl From<String> for Shown {
    fn from(text: String) -> Shown {
        Shown { text, production: None }
    }
}

pub(crate) struct Writer<'w> {
    pub(crate) compiled: &'w Compiled,
    pub(crate) definition: &'w Definition,
    pub(crate) store: &'w Store,
}

impl Writer<'_> {
    pub(crate) fn whole(&self, term: TermId) -> String {
        let text = self.term(term).text;
        if text.is_empty() { self.definition.print(self.store, term).to_string() } else { text }
    }

    fn term(&self, term: TermId) -> Shown {
        stacker::maybe_grow(64 << 10, 4 << 20, || self.term_inside(term))
    }

    fn term_inside(&self, term: TermId) -> Shown {
        let store = self.store;
        let text = |term| match store.view(term) {
            View::String(text) => text,
            _ => unreachable!("words and names are strings"),
        };
        let shown = match store.view(term) {
            View::App { symbol, args } => return self.application(symbol, args),
            View::Bool(value) => value.to_string(),
            View::Int(value) => value.to_big().to_string(),
            View::Bits(value) => format!("{}p{}", value.unsigned(), value.width),
            View::String(text) => quote(text),
            View::Bytes(bytes) => {
                let text: String = bytes.iter().map(|&byte| char::from(byte)).collect();
                format!("b{}", quote(&text))
            }
            View::Token { text: word, .. } => text(word).to_owned(),
            View::Unknown { name, sort, .. } => {
                format!("{}:{}", text(name), readable_sort(&self.definition.sort(sort).name))
            }
            View::List { .. } | View::Set(_) | View::Map(_) => self.collection(term),
        };
        shown.into()
    }

    fn collection(&self, term: TermId) -> String {
        let sort = self.definition.sort_of(self.store, term);
        let symbols = self.definition.sort(sort).kind.collection();
        let symbols = symbols.expect("a collection has the sort of a collection");
        let mut items: Vec<Vec<TermId>> = match self.store.view(term) {
            View::Set(set) => self.store.items(set).into_iter().map(|item| vec![item]).collect(),
            View::Map(map) => {
                self.store.entries(map).into_iter().map(|(key, value)| vec![key, value]).collect()
            }
            View::List { items, .. } => items.iter().map(|&item| vec![item]).collect(),
            _ => unreachable!("the caller has checked it"),
        };
        if !matches!(self.store.view(term), View::List { .. }) {
            // People look things up in a printed map.
            items.sort_by(|a, b| self.store.compare(a[0], b[0]));
        }
        if items.is_empty() {
            return self.application(symbols.unit, &[]).text;
        }
        let items: Vec<String> =
            items.iter().map(|args| self.application(symbols.element, args).text).collect();
        let is_long = items.iter().map(|item| item.len() + 1).sum::<usize>() > WIDTH;
        items.join(if is_long { "\n" } else { " " })
    }

    fn application(&self, symbol: ferrule_term::SymbolId, args: &[TermId]) -> Shown {
        let name = &self.definition.symbol(symbol).name;
        match name.as_str() {
            "kseq{}" => return self.sequence(args).into(),
            "dotk{}" => return ".K".to_owned().into(),
            _ => {}
        }
        let name = readable(name);
        let language = &self.compiled.language;
        // An operation on any sort has that sort in its KORE name, and only there.
        let known = language
            .find_symbol(&name)
            .or_else(|| language.find_symbol(name.split_once('{').map_or(&name, |(name, _)| name)));
        match known.and_then(|symbol| self.compiled.shapes.0.get(&symbol)) {
            Some(Shape::Production(production)) => self.production(*production, args),
            Some(Shape::List(list)) => self.list(*list, args).into(),
            Some(Shape::Nothing) => String::new().into(),
            Some(Shape::Cell) => self.cell(&name, args).into(),
            Some(Shape::CellItem) => self.term(args[args.len() - 1]),
            None => {
                let args: Vec<String> = args.iter().map(|&arg| self.term(arg).text).collect();
                format!("{name}({})", args.join(", ")).into()
            }
        }
    }

    /// `a ~> b`, without the empty end.
    fn sequence(&self, args: &[TermId]) -> String {
        let mut items = vec![self.term(args[0]).text];
        let mut rest = args[1];
        while let View::App { symbol, args } = self.store.view(rest)
            && self.definition.symbol(symbol).name == "kseq{}"
        {
            items.push(self.term(args[0]).text);
            rest = args[1];
        }
        let is_end = matches!(self.store.view(rest), View::App { args: [], symbol } if self.definition.symbol(symbol).name == "dotk{}");
        if !is_end {
            items.push(self.term(rest).text);
        }
        items.join(" ~> ")
    }

    fn list(&self, list: usize, args: &[TermId]) -> String {
        let list = &self.compiled.language.lists[list];
        let mut items = vec![self.item(list.cons, 0, args[0])];
        let mut rest = args[1];
        while let View::App { args: &[first, more], symbol } = self.store.view(rest)
            && self.is_list(symbol)
        {
            items.push(self.item(list.cons, 0, first));
            rest = more;
        }
        let rest = self.term(rest).text;
        items.extend(Some(rest).filter(|rest| !rest.is_empty()));
        items.join(&format!("{} ", list.separator))
    }

    fn is_list(&self, symbol: ferrule_term::SymbolId) -> bool {
        let symbol =
            self.compiled.language.find_symbol(&readable(&self.definition.symbol(symbol).name));
        let shape = symbol.and_then(|symbol| self.compiled.shapes.0.get(&symbol));
        matches!(shape, Some(Shape::List(_)))
    }

    /// `<k> x </k>` in a line, or with a line for each cell in it.
    fn cell(&self, name: &str, args: &[TermId]) -> String {
        let parts = args.iter().map(|&arg| self.term(arg).text);
        let inside = parts.filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n");
        let end = format!("</{}", &name[1..]);
        if !inside.contains('\n') && !inside.starts_with('<') {
            return format!("{name} {inside} {end}");
        }
        let lines: Vec<String> = inside.lines().map(|line| format!("  {line}")).collect();
        format!("{name}\n{}\n{end}", lines.join("\n"))
    }

    fn production(&self, id: ProductionId, args: &[TermId]) -> Shown {
        let mut args = args.iter();
        let mut line = Line::default();
        for (dot, part) in self.compiled.language.production(id).parts.iter().enumerate() {
            match part {
                Part::Terminal(text) => line.push(text, true),
                Part::Sort(_) => {
                    let arg = args.next().expect("a production has as many sorts as arguments");
                    line.push(&self.item(id, dot, *arg), false);
                }
                Part::Regex(_) => unreachable!("only a token has one"),
            }
        }
        Shown { text: line.text, production: Some(id) }
    }

    /// A part of a production, in brackets if it would be read in another way without them. A macro
    /// can group things in a way that the language has no brackets for. Then there are none here.
    fn item(&self, parent: ProductionId, dot: usize, term: TermId) -> String {
        let shown = self.term(term);
        let count = self.compiled.language.production(parent).parts.len();
        // ponytail: only the priorities of a parent and its child are looked at. A deeper child at
        // the edge can still be read in another way. If that matters, read the text back and compare.
        let fits = shown.production.is_none_or(|child| {
            self.compiled.grammar.may_stand(parent, child, dot, [dot == 0, dot + 1 == count])
        });
        let brackets = shown.production.filter(|_| !fits).and_then(|child| {
            let Part::Sort(slot) = self.compiled.language.production(parent).parts[dot] else {
                return None;
            };
            self.brackets(slot, self.compiled.language.production(child).sort)
        });
        match brackets {
            Some([open, close]) => format!("{open}{}{close}", shown.text),
            None => shown.text,
        }
    }

    /// The brackets that turn a term of one sort into something that fits where another is wanted.
    fn brackets(&self, wanted: SortId, found: SortId) -> Option<[&str; 2]> {
        let Compiled { language, order, .. } = self.compiled;
        language.productions.iter().find_map(|production| match &production.parts[..] {
            [Part::Terminal(open), Part::Sort(inside), Part::Terminal(close)]
                if production.kind == Kind::Bracket
                    && order.is_below(production.sort, wanted)
                    && order.is_below(found, *inside) =>
            {
                Some([&open[..], close])
            }
            _ => None,
        })
    }
}

/// A line of text that leaves out the spaces that people leave out.
#[derive(Default)]
struct Line {
    text: String,
    ends_in_word: bool,
}

impl Line {
    fn push(&mut self, part: &str, is_terminal: bool) {
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let is_call = self.ends_in_word && is_terminal && part.starts_with(['(', '[']);
        let is_tight = self.text.is_empty()
            || part.is_empty()
            || is_call
            || self.text.ends_with(['(', '['])
            || is_terminal && [",", ";", ")", "]"].contains(&part);
        if !is_tight {
            self.text.push(' ');
        }
        self.text.push_str(part);
        self.ends_in_word = self.text.ends_with(is_word);
    }
}
