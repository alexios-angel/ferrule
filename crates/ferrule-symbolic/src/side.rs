//! One of the two programs that are compared, or the only one: its definition and its terms.
//!
//! The definition says how a program starts and ends in the terms of `observe.k`.

use crate::gave_up::GaveUp;
use crate::value::ValueId;
use ferrule_engine::Engine;
use ferrule_term::{SortId, Store, SymbolId, TermId, View};
use num_bigint::BigUint;
use std::cmp::Reverse;
use std::collections::{BTreeMap, VecDeque};

/// The definition that runs, and its terms.
pub struct Side<'e> {
    /// The rules of its language.
    pub engine: &'e Engine,
    /// Its terms.
    pub store: Store,
}

/// Bytes by their address.
pub(crate) type Bytes = BTreeMap<BigUint, u8>;

/// A call that a program has made.
#[derive(Clone, Debug)]
pub struct Call {
    /// An address, or something else that the definition uses for it.
    pub target: TermId,
    /// Machine values.
    pub arguments: Vec<TermId>,
    /// The memory just before the call.
    pub memory: TermId,
}

/// How a run has ended.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum End {
    /// Normally, with or without a value.
    Returned(Option<ValueId>),
    /// Nobody may rely on what happens then.
    Undefined(String),
    /// It isn't known what happens then.
    Open(String),
    /// The language doesn't allow the program.
    Refused(String),
}

impl Side<'_> {
    /// A term as text.
    pub fn print(&self, term: TermId) -> String {
        self.engine.definition().print(&self.store, term).to_string()
    }

    /// The content of the first cell with this name, such as `<k>`.
    pub fn cell(&self, configuration: TermId, name: &str) -> Option<TermId> {
        let mut open = VecDeque::from([configuration]);
        while let Some(term) = open.pop_front() {
            let View::App { symbol, args } = self.store.view(term) else { continue };
            let own = self.engine.name(symbol);
            if own == name {
                return args.first().copied();
            }
            if own.starts_with('<') {
                open.extend(args);
            }
        }
        None
    }

    /// The place that the program gets to with the next step.
    pub(crate) fn enters(&self, configuration: TermId) -> Option<i64> {
        let View::App { args: &[first, _], .. } = self.store.view(self.cell(configuration, "<k>")?)
        else {
            return None;
        };
        match self.store.view(first) {
            View::App { symbol, args: &[place] } if self.engine.name(symbol) == "enter" => {
                self.number(place)
            }
            _ => None,
        }
    }

    fn number(&self, term: TermId) -> Option<i64> {
        match self.store.view(term) {
            View::Int(number) => i64::try_from(&*number.to_big()).ok(),
            _ => None,
        }
    }

    /// Which state to go on with: the one that is deepest inside of something, and then the one
    /// that is first in the program. So the others wait where they can meet it.
    pub(crate) fn order(&self, configuration: TermId) -> (Reverse<usize>, i64) {
        let mut length = 0;
        let mut rest = self.cell(configuration, "<k>");
        while let Some(View::App { args: &[_, next], .. }) = rest.map(|rest| self.store.view(rest))
        {
            (length, rest) = (length + 1, Some(next));
        }
        let at = self.cell(configuration, "<at>").and_then(|at| self.number(at));
        (Reverse(length), at.unwrap_or(0))
    }
}

/// The terms of `observe.k`.
impl Side<'_> {
    fn required(&self, name: &str) -> Result<SymbolId, GaveUp> {
        self.engine.find(name).ok_or_else(|| {
            GaveUp::because(format!("the definition has no {name:?}; observe.k says what it needs"))
        })
    }

    pub(crate) fn apply(&mut self, name: &str, args: &[TermId]) -> Result<TermId, GaveUp> {
        let symbol = self.required(name)?;
        Ok(self.store.app(symbol, args))
    }

    pub(crate) fn argument_sort(&self, name: &str, index: usize) -> Result<SortId, GaveUp> {
        let symbol = self.required(name)?;
        let sort = self.engine.definition().symbol(symbol).args.get(index).copied();
        sort.ok_or_else(|| GaveUp::because(format!("{name:?} isn't as in observe.k")))
    }

    pub(crate) fn string(&self, term: TermId) -> String {
        match self.store.view(term) {
            View::String(text) => text.to_owned(),
            _ => self.print(term),
        }
    }

    pub(crate) fn input(
        &mut self,
        arguments: &[TermId],
        [memory, registers]: [TermId; 2],
        answers: &[TermId],
    ) -> Result<TermId, GaveUp> {
        let list = self.argument_sort("input", 0)?;
        let arguments = self.store.list(list, arguments);
        let answers = self.store.list(list, answers);
        self.apply("input", &[arguments, memory, answers, registers])
    }

    /// What a call gives. What it has written is a map from addresses to bytes, or a memory.
    pub(crate) fn answer(
        &mut self,
        result: TermId,
        written: TermId,
        registers: TermId,
    ) -> Result<TermId, GaveUp> {
        self.apply("answer", &[result, written, registers])
    }

    /// The content of a cell that a language has to have, even if it has no use for it. Otherwise a cell
    /// with a wrong name would look like a language without calls or without memory.
    pub fn needed_cell(&self, configuration: TermId, name: &str) -> Result<TermId, GaveUp> {
        let missing = || GaveUp::because(format!("the configuration has no {name}"));
        self.cell(configuration, name).ok_or_else(missing)
    }

    /// Every call that a program has made.
    pub fn calls(&self, configuration: TermId) -> Result<Vec<Call>, GaveUp> {
        let odd = || GaveUp::because("the cell <calls> has something that isn't a call");
        let calls = self.needed_cell(configuration, "<calls>")?;
        let View::List { items, .. } = self.store.view(calls) else { return Err(odd()) };
        let call = |&call: &TermId| match self.store.view(call) {
            View::App { symbol, args: &[target, arguments, memory] }
                if self.engine.name(symbol) == "called" =>
            {
                Ok(Call { target, arguments: self.store.parts(arguments), memory })
            }
            _ => Err(odd()),
        };
        items.iter().map(call).collect()
    }

    /// A memory with these bytes, and zeros everywhere else.
    pub(crate) fn zeros(&mut self, bytes: &Bytes) -> Result<TermId, GaveUp> {
        let sort = self.argument_sort("zeros", 0)?;
        let map = write_map(&mut self.store, sort, bytes);
        self.apply("zeros", &[map])
    }

    /// A configuration with something else in a cell.
    pub(crate) fn with_cell(&mut self, term: TermId, name: &str, content: TermId) -> TermId {
        let View::App { symbol, args } = self.store.view(term) else { return term };
        let own = self.engine.name(symbol);
        if own == name {
            return self.store.app(symbol, &[content]);
        }
        if !own.starts_with('<') {
            return term;
        }
        let args = args.to_vec();
        let args: Vec<TermId> =
            args.into_iter().map(|arg| self.with_cell(arg, name, content)).collect();
        self.store.app(symbol, &args)
    }

    /// The first cell of this sort.
    pub(crate) fn of_sort(&self, term: TermId, sort: SortId) -> Option<TermId> {
        let View::App { symbol, args } = self.store.view(term) else { return None };
        if self.engine.definition().symbol(symbol).result == sort {
            return Some(term);
        }
        let is_cell = self.engine.name(symbol).starts_with('<');
        args.iter().filter(|_| is_cell).find_map(|&arg| self.of_sort(arg, sort))
    }

    /// The only thing in the cell `<k>`.
    pub fn only_term(&self, term: TermId) -> Option<TermId> {
        let parts = self.store.parts(self.cell(term, "<k>")?);
        let &[first, rest] = &parts[..] else { return None };
        self.store.parts(rest).is_empty().then_some(first)
    }

    /// The only thing in the cell `<k>`: its name and its arguments.
    pub fn only_item(&self, term: TermId) -> Option<(&str, &[TermId])> {
        let View::App { args: &[first, rest], .. } = self.store.view(self.cell(term, "<k>")?)
        else {
            return None;
        };
        match (self.store.view(first), self.store.view(rest)) {
            (View::App { symbol, args }, View::App { args: [], .. }) => {
                Some((self.engine.name(symbol), args))
            }
            _ => None,
        }
    }
}

/// A map from addresses to the bytes that start there.
pub(crate) fn write_map(store: &mut Store, sort: SortId, bytes: &Bytes) -> TermId {
    let mut runs: Vec<(BigUint, Vec<u8>)> = Vec::new();
    for (address, &byte) in bytes {
        match runs.last_mut() {
            Some((start, run)) if &*start + run.len() == *address => run.push(byte),
            _ => runs.push((address.clone(), vec![byte])),
        }
    }
    let mut map = store.empty_map(sort);
    for (address, run) in runs {
        let (key, value) = (store.int(&address.into()), store.bytes(&run));
        let View::Map(inside) = store.view(map) else { unreachable!("it was made as a map") };
        map = store.insert_entry(inside, key, value);
    }
    map
}
