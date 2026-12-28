//! A language definition as data: its sorts, symbols and rules.

use ferrule_term::{Collection, SortId, Store, SymbolId, TermId, View};
use std::collections::HashMap;
use std::sync::Arc;

/// A language definition.
pub struct Definition {
    /// The terms that the rules are made of.
    pub store: Arc<Store>,
    /// The sorts, by [`SortId`].
    pub sorts: Vec<Sort>,
    /// The symbols, by [`SymbolId`].
    pub symbols: Vec<Symbol>,
    /// The rules, in the order of the file.
    pub rules: Vec<Rule>,
    /// What the author claims about programs. Nothing is computed with these.
    pub claims: Vec<Rule>,
    /// The function that builds the first configuration from the program.
    pub initializer: Option<SymbolId>,
    /// The one symbol with [`Role::Both`].
    pub both: SymbolId,
    /// Writes a term as its author would. KORE doesn't say how.
    pub writer: Option<Writer>,
    pub(crate) sort_names: HashMap<String, SortId>,
    pub(crate) symbol_names: HashMap<String, SymbolId>,
    pub(crate) values: ValueSorts,
}

/// Writes a term of a definition for people to read.
pub type Writer = Box<dyn Fn(&Definition, &Store, TermId) -> String + Send + Sync>;

/// The sorts of the values that don't carry their own.
#[derive(Default)]
pub(crate) struct ValueSorts {
    pub(crate) boolean: Option<SortId>,
    pub(crate) int: Option<SortId>,
    pub(crate) string: Option<SortId>,
    pub(crate) bytes: Option<SortId>,
    /// One for each number of bits.
    pub(crate) bits: HashMap<u32, SortId>,
    /// One for all numbers of bits. A definition has either this or some of the others.
    pub(crate) any_bits: Option<SortId>,
}

impl ValueSorts {
    fn of_bits(&self, width: u32) -> Option<SortId> {
        self.any_bits.or_else(|| self.bits.get(&width).copied())
    }
}

/// A sort.
pub struct Sort {
    /// The name in KORE, such as `SortMInt{Sort8{}}`.
    pub name: String,
    /// What its values are.
    pub kind: SortKind,
    /// Every sort whose terms belong to this one, itself included: one bit for each [`SortId`].
    pub(crate) members: Vec<u64>,
}

/// What the values of a sort are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortKind {
    /// Symbols applied to arguments.
    Plain,
    /// Words such as identifiers, and maybe symbols applied to arguments as well.
    Words,
    /// `true` and `false`.
    Bool,
    /// Integers of any size.
    Int,
    /// Machine integers with this many bits.
    Bits(u32),
    /// Machine integers that carry their number of bits.
    AnyBits,
    /// Text.
    String,
    /// Sequences of bytes.
    Bytes,
    /// Lists.
    List(CollectionSymbols),
    /// Sets.
    Set(CollectionSymbols),
    /// Maps.
    Map(CollectionSymbols),
}

impl SortKind {
    /// Whether everything of this sort is a single value, and never a symbol with arguments.
    pub fn is_value(self) -> bool {
        use SortKind::{AnyBits, Bits, Bool, Bytes, Int, String};
        matches!(self, Bool | Int | Bits(_) | AnyBits | String | Bytes)
    }

    /// The symbols that write a list, a set or a map, if the values are one of these.
    pub fn collection(self) -> Option<CollectionSymbols> {
        match self {
            SortKind::List(symbols) | SortKind::Set(symbols) | SortKind::Map(symbols) => {
                Some(symbols)
            }
            _ => None,
        }
    }
}

/// The three symbols with which KORE writes a list, a set or a map.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CollectionSymbols {
    /// The empty one.
    pub unit: SymbolId,
    /// The one with a single item or entry.
    pub element: SymbolId,
    /// Two put together.
    pub concat: SymbolId,
}

/// A symbol. One with sort parameters is a symbol of its own for each choice of them.
pub struct Symbol {
    /// The name in KORE, such as `Lblfoo{}`.
    pub name: String,
    /// The sorts of its arguments.
    pub args: Vec<SortId>,
    /// The sort of the result.
    pub result: SortId,
    /// What an application of it is.
    pub role: Role,
    /// The built-in operation that implements it.
    pub hook: Option<String>,
    /// The symbols that say the same about smaller sorts. An application of this one turns into one
    /// of those if its arguments fit, so a pattern with this one has to match those as well.
    pub overloads: Vec<SymbolId>,
}

/// What an application of a symbol is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    /// A piece of data.
    Constructor,
    /// A piece of data, unless one of the symbol's rules turns it into something else.
    /// `anywhere` rules and overloaded syntax do that.
    Rewritten,
    /// Something to be computed.
    Function,
    /// Only on left sides: matches when both arguments do. K writes it as `PATTERN #as VARIABLE`.
    Both,
}

/// A rule.
pub struct Rule {
    /// When it is tried.
    pub kind: RuleKind,
    /// The pattern. Its variables are unknowns.
    pub left: TermId,
    /// What it becomes.
    pub right: TermId,
    /// The side condition, or `true`.
    pub requires: TermId,
    /// What holds afterwards, or `true`.
    pub ensures: TermId,
    /// Rules with a smaller number are tried first.
    pub priority: u32,
    /// The name that the author gave it.
    pub label: Option<String>,
    /// Where the author wrote it. A rule that K has added is only in the KORE text.
    pub origin: Origin,
    /// A simplification rule only fits if these variables are known. All of them, if the list is
    /// empty.
    pub concrete: Option<Vec<TermId>>,
    /// The same for variables that aren't known.
    pub symbolic: Option<Vec<TermId>>,
    /// The author vouches for a simplification rule or a claim, so it is used without a proof.
    pub trusted: bool,
}

/// When a rule is tried.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RuleKind {
    /// On the whole configuration: a step of the program.
    Rewrite,
    /// On every application of the symbol on its left side.
    Equation,
    /// Only on terms with unknowns.
    Simplification,
}

/// A place in a source file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Origin {
    /// The file.
    pub file: String,
    /// The line, counted from 1.
    pub line: u32,
}

impl Definition {
    /// A term for people to read: as its author would write it, or as KORE if that isn't known.
    pub fn show(&self, store: &Store, term: TermId) -> String {
        match &self.writer {
            Some(write) => write(self, store, term),
            None => self.print(store, term).to_string(),
        }
    }

    /// The sort with this number.
    pub fn sort(&self, sort: SortId) -> &Sort {
        &self.sorts[sort.0 as usize]
    }

    /// The symbol with this number.
    pub fn symbol(&self, symbol: SymbolId) -> &Symbol {
        &self.symbols[symbol.0 as usize]
    }

    /// The sort with this name in KORE.
    pub fn find_sort(&self, name: &str) -> Option<SortId> {
        self.sort_names.get(name).copied()
    }

    /// The symbol with this name in KORE.
    pub fn find_symbol(&self, name: &str) -> Option<SymbolId> {
        self.symbol_names.get(name).copied()
    }

    /// The first sort with values of this kind.
    pub fn sort_with(&self, kind: SortKind) -> Option<SortId> {
        let found = self.sorts.iter().position(|sort| sort.kind == kind)?;
        Some(SortId(u32::try_from(found).expect("sorts have numbers")))
    }

    /// Whether every term of the sort `small` also belongs to `large`.
    pub fn is_subsort(&self, small: SortId, large: SortId) -> bool {
        is_member(&self.sort(large).members, small)
    }

    /// Whether some sort belongs to both of these. Then a term of the one can be of the other.
    pub fn have_common_subsort(&self, a: SortId, b: SortId) -> bool {
        self.sort(a).members.iter().zip(&self.sort(b).members).any(|(a, b)| a & b != 0)
    }

    /// An empty store for terms of this definition.
    pub fn new_store(&self) -> Store {
        Store::above(Arc::clone(&self.store))
    }

    /// The first configuration for values such as `("PGM", program)`: a call of the definition's
    /// initializer, which is still to be computed. A definition without one gives nothing.
    pub fn start(&self, store: &mut Store, values: &[(&str, TermId)]) -> Option<TermId> {
        let initializer = self.initializer?;
        let mut map = store.empty_map(*self.symbol(initializer).args.first()?);
        let name = self.find_sort("SortKConfigVar{}")?;
        for (variable, value) in values {
            let key = store.token(name, &format!("${variable}"));
            let View::Map(entries) = store.view(map) else { return None };
            map = store.insert_entry(entries, key, *value);
        }
        Some(store.app(initializer, &[map]))
    }

    /// Whether the configuration, or a rule, uses the variable with this name.
    pub fn asks_for(&self, variable: &str) -> bool {
        let Some(sort) = self.find_sort("SortKConfigVar{}") else { return false };
        let mut store = self.new_store();
        let before = store.len();
        store.token(sort, &format!("${variable}"));
        store.len() == before
    }

    /// The smallest sort that a term belongs to.
    pub fn sort_of(&self, store: &Store, term: TermId) -> SortId {
        sort_of(&self.symbols, &self.values, store, term)
    }

    /// Whether the definition has a sort for this value. If it uses only some operations of K's
    /// library, there may be none for what they give.
    pub fn has_sort_for(&self, store: &Store, value: TermId) -> bool {
        let sort = match store.view(value) {
            View::Int(_) => self.values.int,
            View::Bits(bits) => self.values.of_bits(bits.width),
            View::Bool(_) => self.values.boolean,
            View::String(_) => self.values.string,
            View::Bytes(_) => self.values.bytes,
            _ => return true,
        };
        sort.is_some()
    }
}

pub(crate) fn is_member(members: &[u64], sort: SortId) -> bool {
    members[sort.0 as usize / 64] >> (sort.0 % 64) & 1 == 1
}

pub(crate) fn sort_of(
    symbols: &[Symbol],
    values: &ValueSorts,
    store: &Store,
    term: TermId,
) -> SortId {
    let sort = match store.view(term) {
        View::App { symbol, args } => match &symbols[symbol.0 as usize] {
            // KORE gives `\and` the sort of the variable in it.
            Symbol { role: Role::Both, .. } => return sort_of(symbols, values, store, args[1]),
            symbol => Some(symbol.result),
        },
        View::Bool(_) => values.boolean,
        View::Int(_) => values.int,
        View::Bits(bits) => values.of_bits(bits.width),
        View::String(_) => values.string,
        View::Bytes(_) => values.bytes,
        View::Token { sort, .. }
        | View::Unknown { sort, .. }
        | View::List { sort, .. }
        | View::Set(Collection { sort, .. })
        | View::Map(Collection { sort, .. }) => Some(sort),
    };
    sort.expect("a value is only made when the definition has its sort")
}
