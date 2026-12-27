//! The cells of a configuration, and the symbols that belong to them.

use crate::attributes::{Attributes, Sentences};
use crate::language::{Kind, Language, Role, SortId, Symbol, SymbolId};
use crate::outer::{string_length, unquote};
use crate::source::{Place, Problem, number, problem};
use crate::term::Term;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct CellId(pub(crate) u32);

/// A cell as it is written: `<k color="green"> $PGM:Pgm </k>`.
pub(crate) struct Written {
    pub(crate) place: Place,
    pub(crate) name: String,
    pub(crate) attributes: Attributes,
    pub(crate) inside: Inside,
}

pub(crate) enum Inside {
    Cells(Vec<Written>),
    /// The text in the cell, and where it starts.
    Text(Place, String),
}

/// How often a cell can be there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Count {
    One,
    /// Once or not at all, for which there is this symbol.
    Optional(SymbolId),
    Many(Collection),
}

/// The symbols of a collection of cells.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Collection {
    pub(crate) sort: SortId,
    pub(crate) unit: SymbolId,
    pub(crate) item: SymbolId,
    pub(crate) concat: SymbolId,
    /// Whether each cell is found by its first cell.
    pub(crate) has_keys: bool,
}

pub(crate) struct Cell {
    pub(crate) place: Place,
    pub(crate) name: String,
    pub(crate) sort: SortId,
    pub(crate) parent: Option<CellId>,
    pub(crate) children: Vec<CellId>,
    /// The sort of what is in it, unless it holds cells.
    pub(crate) content: Option<SortId>,
    /// What is in it at the start. For cells in a cell, that follows from theirs.
    pub(crate) initial: Option<Term>,
    pub(crate) count: Count,
    pub(crate) symbol: SymbolId,
    /// Builds the cell as it is at the start.
    pub(crate) init: SymbolId,
    /// Whether that takes the map with the program and the input.
    pub(crate) needs_input: bool,
    /// For some of its cells: a term with one argument for each, and what stands for a cell that
    /// isn't among them.
    pub(crate) fragment: Option<SymbolId>,
    pub(crate) missing: Option<SymbolId>,
}

/// The configuration.
pub(crate) struct Cells {
    pub(crate) list: Vec<Cell>,
}

impl Cells {
    /// The cell around everything.
    pub(crate) const TOP: CellId = CellId(0);

    pub(crate) fn cell(&self, id: CellId) -> &Cell {
        &self.list[id.0 as usize]
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = CellId> + use<> {
        (0..number(self.list.len())).map(CellId)
    }

    /// The only cell with this name.
    pub(crate) fn find(&self, name: &str) -> Option<CellId> {
        self.ids().find(|&id| self.cell(id).name == name)
    }

    /// The child of the first cell in which the second one is, or which it is.
    pub(crate) fn towards(&self, parent: CellId, mut cell: CellId) -> Option<CellId> {
        while let Some(next) = self.cell(cell).parent {
            if next == parent {
                return Some(cell);
            }
            cell = next;
        }
        None
    }

    /// Adds a cell with its symbols. What is in it must be there already.
    pub(crate) fn add(
        &mut self,
        language: &mut Language,
        written: &Written,
        children: Vec<CellId>,
        initial: Option<(SortId, Term)>,
    ) -> Result<CellId, Problem> {
        let id = CellId(number(self.list.len()));
        let mut maker = Maker { language, place: written.place, base: sort_name(&written.name) };
        let mut cell = Cell {
            place: written.place,
            name: written.name.clone(),
            sort: maker.sort(""),
            parent: None,
            children,
            content: None,
            initial: None,
            count: Count::One,
            // Until the next two are made.
            symbol: SymbolId(0),
            init: SymbolId(0),
            needs_input: false,
            fragment: None,
            missing: None,
        };
        if let Some((sort, term)) = initial {
            cell.needs_input = term.any(&|term| matches!(term, Term::Variable(..)));
            (cell.content, cell.initial) = (Some(sort), Some(term));
        } else {
            cell.needs_input = cell.children.iter().any(|&child| self.cell(child).needs_input);
        }
        let key = cell.children.first().map(|&child| self.cell(child).sort);
        cell.count = maker.count(&written.attributes, cell.sort, key)?;
        self.add_symbols(&mut maker, &mut cell)?;
        self.list.push(cell);
        Ok(id)
    }

    fn add_symbols(&self, maker: &mut Maker, cell: &mut Cell) -> Result<(), Problem> {
        let name = format!("<{}>", cell.name);
        let args = match cell.content {
            Some(content) => vec![content],
            None => cell.children.iter().map(|&child| self.held_sort(child)).collect(),
        };
        cell.symbol = maker.symbol(&name, args, cell.sort, Role::Constructor)?;
        let input = if cell.needs_input { vec![maker.language.sort("Map")] } else { Vec::new() };
        let (result, is_many) = match cell.count {
            Count::Many(collection) => (collection.sort, true),
            _ => (cell.sort, false),
        };
        let init = format!("init{}Cell", maker.base);
        cell.init = maker.symbol(&init, input, result, Role::Function)?;
        if cell.content.is_none() {
            cell.fragment = Some(maker.fragment(self, &cell.name, &cell.children)?);
        }
        if !is_many {
            cell.missing = Some(maker.missing(cell.sort)?);
        }
        Ok(())
    }

    /// The sort of what a cell holds for this child.
    pub(crate) fn held_sort(&self, child: CellId) -> SortId {
        match self.cell(child).count {
            Count::Many(collection) => collection.sort,
            _ => self.cell(child).sort,
        }
    }

    /// Turns the list round, so that the top comes first, and tells each cell where it is.
    pub(crate) fn finish(&mut self) {
        self.list.reverse();
        let last = number(self.list.len() - 1);
        for index in 0..self.list.len() {
            let children: Vec<CellId> =
                self.list[index].children.iter().map(|child| CellId(last - child.0)).collect();
            for child in &children {
                self.list[child.0 as usize].parent = Some(CellId(number(index)));
            }
            self.list[index].children = children;
        }
    }
}

/// Makes the sorts and symbols of one cell.
struct Maker<'m> {
    language: &'m mut Language,
    place: Place,
    /// The name of the cell as it is in the names of sorts.
    base: String,
}

impl Maker<'_> {
    fn sort(&mut self, end: &str) -> SortId {
        self.language.declare_sort(&format!("{}Cell{end}", self.base))
    }

    fn symbol(
        &mut self,
        name: &str,
        args: Vec<SortId>,
        result: SortId,
        role: Role,
    ) -> Result<SymbolId, Problem> {
        self.hooked(name, args, result, role, None)
    }

    fn hooked(
        &mut self,
        name: &str,
        args: Vec<SortId>,
        result: SortId,
        role: Role,
        hook: Option<String>,
    ) -> Result<SymbolId, Problem> {
        let symbol = Symbol { name: name.to_owned(), args, result, role, hook, widths: None };
        self.language.add_symbol(symbol).map_err(|message| (self.place, message))
    }

    /// `<x>-fragment`, with one argument for each cell in it.
    fn fragment(
        &mut self,
        cells: &Cells,
        name: &str,
        children: &[CellId],
    ) -> Result<SymbolId, Problem> {
        let args = children.iter().map(|&child| match cells.cell(child).count {
            Count::Many(collection) => collection.sort,
            _ => {
                let missing = cells.cell(child).missing.expect("such a cell has the symbol");
                self.language.symbol(missing).result
            }
        });
        let args = args.collect();
        let result = self.sort("Fragment");
        self.symbol(&format!("<{name}>-fragment"), args, result, Role::Constructor)
    }

    /// `noXCell`, which says in a fragment that the cell isn't there.
    fn missing(&mut self, sort: SortId) -> Result<SymbolId, Problem> {
        let or_missing = self.sort("Opt");
        self.language.add_everywhere(or_missing, Vec::new(), Kind::Subsort(sort));
        self.symbol(&format!("no{}Cell", self.base), Vec::new(), or_missing, Role::Constructor)
    }

    fn count(
        &mut self,
        attributes: &Attributes,
        cell: SortId,
        key: Option<SortId>,
    ) -> Result<Count, Problem> {
        match attributes.text("multiplicity") {
            None | Some("1") => Ok(Count::One),
            Some("?") => {
                let name = format!(".{}Cell", self.base);
                self.symbol(&name, Vec::new(), cell, Role::Constructor).map(Count::Optional)
            }
            Some("*") => self.collection(attributes, cell, key).map(Count::Many),
            Some(other) => problem(self.place, format!("unknown multiplicity '{other}'")),
        }
    }

    fn collection(
        &mut self,
        attributes: &Attributes,
        cell: SortId,
        key: Option<SortId>,
    ) -> Result<Collection, Problem> {
        let kind = attributes.text("type").unwrap_or("Bag");
        let item_args = match (kind, key) {
            ("Map", Some(key)) => vec![key, cell],
            ("Map", None) => {
                return problem(self.place, "a cell in a map needs cells in it, the key first");
            }
            ("Set" | "List", _) => vec![cell],
            _ => {
                let message = format!("a cell can be in a 'Map', 'Set' or 'List', not in a {kind}");
                return problem(self.place, message);
            }
        };
        let sort = self.sort(kind);
        let mut make = |start: &str, end: &str, args, hook: &str| {
            let name = format!("{start}{}Cell{kind}{end}", self.base);
            let hook = Some(format!("{}.{hook}", kind.to_uppercase()));
            self.hooked(&name, args, sort, Role::Function, hook)
        };
        let collection = Collection {
            sort,
            unit: make(".", "", Vec::new(), "unit")?,
            item: make("", "Item", item_args, "element")?,
            concat: make("_", "_", vec![sort, sort], "concat")?,
            has_keys: kind == "Map",
        };
        self.describe(collection, kind);
        Ok(collection)
    }

    /// Gives the sort of a collection the attributes that `Map` and the like have.
    fn describe(&mut self, collection: Collection, kind: &str) {
        let Collection { sort, unit, item, concat, .. } = collection;
        let mut attributes = Attributes::default();
        attributes.add(self.place, "hook", &format!("{}.{kind}", kind.to_uppercase()));
        for (name, symbol) in [("unit", unit), ("element", item), ("concat", concat)] {
            attributes.add(self.place, name, &self.language.symbol(symbol).name);
        }
        self.language.sorts[sort.0 as usize].attributes = attributes;
    }
}

/// `nextLoc` is `NextLoc` in the names of sorts, and `my-cell` is `MyCell`.
fn sort_name(cell: &str) -> String {
    let words = cell.split('-').map(|word| {
        let (first, rest) = word.split_at(word.chars().next().map_or(0, char::len_utf8));
        first.to_uppercase() + rest
    });
    words.collect()
}

/// Reads the cells of a configuration.
pub(crate) fn read(place: Place, text: &str) -> Result<Vec<Written>, Problem> {
    let mut reader = Reader { start: place, text, at: 0 };
    let mut cells = Vec::new();
    while !reader.rest().is_empty() {
        cells.push(reader.cell()?);
    }
    if cells.is_empty() { problem(place, "a configuration needs a cell") } else { Ok(cells) }
}

struct Reader<'t> {
    start: Place,
    text: &'t str,
    at: usize,
}

impl<'t> Reader<'t> {
    /// What comes next, after any space.
    fn rest(&mut self) -> &'t str {
        self.at = self.text.len() - self.text[self.at..].trim_start().len();
        &self.text[self.at..]
    }

    fn place(&self) -> Place {
        self.start.after(self.at)
    }

    fn cell(&mut self) -> Result<Written, Problem> {
        let rest = self.rest();
        let place = self.place();
        let Some(name) = cell_name(rest) else {
            return problem(place, "expected a cell such as <k> here");
        };
        self.at += name.len() + 1;
        let attributes = self.attributes()?;
        attributes.check(Sentences::Cell)?;
        let close = format!("</{name}>");
        // A cell can't stand in one with the same name.
        let Some(length) = self.text[self.at..].find(&close) else {
            return problem(place, format!("the end of this cell, {close}, is missing"));
        };
        let end = self.at + length;
        let inside = if cell_name(self.rest()).is_some() {
            let mut cells = Vec::new();
            while !self.rest().starts_with("</") {
                cells.push(self.cell()?);
            }
            if self.at != end {
                return problem(self.place(), format!("expected {close} here"));
            }
            Inside::Cells(cells)
        } else {
            Inside::Text(self.place(), self.text[self.at.min(end)..end].trim_end().to_owned())
        };
        self.at = end + close.len();
        Ok(Written { place, name: name.to_owned(), attributes, inside })
    }

    /// `color="green"` and the like, up to the `>`.
    fn attributes(&mut self) -> Result<Attributes, Problem> {
        let mut attributes = Attributes::default();
        loop {
            let rest = self.rest();
            let place = self.place();
            if rest.starts_with('>') {
                self.at += 1;
                return Ok(attributes);
            }
            let wrong = "expected '>' or an attribute such as color=\"green\" here";
            let Some((name, value)) = rest.split_once('=') else { return problem(place, wrong) };
            let quoted = value.trim_start();
            let length = quoted.starts_with('"').then(|| string_length(quoted)).flatten();
            let Some(length) = length else { return problem(place, wrong) };
            let value = unquote(&quoted[..length]).map_err(|message| (place, message))?;
            attributes.add(place, name.trim(), &value);
            self.at = self.text.len() - quoted.len() + length;
        }
    }
}

/// The name of the cell that starts here, if one does.
fn cell_name(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('<')?;
    let length = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))?;
    let is_end = rest[length..].starts_with([' ', '>', '\n', '\t']);
    (length > 0 && is_end && !rest.starts_with('-')).then_some(&rest[..length])
}
