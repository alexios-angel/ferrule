//! Turns Python data into terms.

use crate::language::Terms;
use crate::places::{Class, Fitting};
use crate::term::Term;
use ferrule_kore::{SortKind, readable};
use ferrule_term::{SortId, SymbolId, TermId, View};
use num_bigint::BigInt;
use pyo3::exceptions::{PyRecursionError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyDict, PyFrozenSet, PyInt, PyList, PySet, PyString, PyTuple};
use std::sync::Arc;

/// Data may be this deep. The stack grows with it, so the limit is only there for data that never
/// ends, such as a `default` that keeps giving new objects.
const MOST_LEVELS: u32 = 100_000;

/// When less than this many bytes of the stack are left, it grows by so many more.
const STACK_LEFT: usize = 64 << 10;
const STACK_MORE: usize = 1 << 20;

/// What is wrong with some data, and where.
pub(crate) struct Wrong {
    /// The way to it, from the inside out.
    place: Vec<String>,
    problem: Problem,
}

enum Problem {
    Type(String),
    Value(String),
    TooDeep,
    /// The caller's own `default` has raised this.
    Raised(PyErr),
}

impl Wrong {
    fn new(problem: Problem) -> Wrong {
        Wrong { place: Vec::new(), problem }
    }

    /// The same problem, seen from one level further out.
    fn at(mut self, step: String) -> Wrong {
        self.place.push(step);
        self
    }

    /// The exception, which names the place, such as `data[3][2]`.
    pub(crate) fn raise(self, py: Python<'_>, root: &str) -> PyErr {
        let steps = self.place.iter().rev().map(String::as_str);
        let place: String = [root].into_iter().chain(steps).collect();
        let placed = |message: String| match place.as_str() {
            "" => message,
            place => format!("{place}: {message}"),
        };
        match self.problem {
            Problem::Type(message) => PyTypeError::new_err(placed(message)),
            Problem::Value(message) => PyValueError::new_err(placed(message)),
            Problem::TooDeep => PyRecursionError::new_err("the data is nested too deeply"),
            Problem::Raised(error) => {
                let note = format!("Ferrule was converting {place}");
                match error.value(py).call_method1("add_note", (note,)) {
                    Ok(_) => error,
                    Err(other) => other,
                }
            }
        }
    }
}

impl From<PyErr> for Wrong {
    fn from(error: PyErr) -> Wrong {
        Wrong::new(Problem::Raised(error))
    }
}

fn wrong_type(message: impl Into<String>) -> Wrong {
    Wrong::new(Problem::Type(message.into()))
}

/// A term and the smallest sort that it belongs to.
type Typed = (TermId, SortId);

pub(crate) struct Converter<'a, 'py> {
    /// Where the terms go.
    pub(crate) terms: &'a Arc<Terms>,
    /// Turns objects of other classes into data that is understood here.
    pub(crate) default: Option<Bound<'py, PyAny>>,
}

impl<'py> Converter<'_, 'py> {
    /// The term for some data. `place` is the sort that it has to belong to, if there is one.
    pub(crate) fn convert(
        &self,
        data: &Bound<'py, PyAny>,
        place: Option<SortId>,
        depth: u32,
    ) -> Result<TermId, Wrong> {
        if depth > MOST_LEVELS {
            return Err(Wrong::new(Problem::TooDeep));
        }
        let convert = || self.convert_any(data, place, depth);
        let (term, sort) = stacker::maybe_grow(STACK_LEFT, STACK_MORE, convert)?;
        match place {
            Some(place) if !self.terms.language.engine.definition().is_subsort(sort, place) => {
                let [place, sort] = [place, sort].map(|sort| self.terms.language.sort_name(sort));
                Err(wrong_type(format!("expected {place}, not {sort}")))
            }
            _ => Ok(term),
        }
    }

    fn convert_any(
        &self,
        data: &Bound<'py, PyAny>,
        place: Option<SortId>,
        depth: u32,
    ) -> Result<Typed, Wrong> {
        if let Ok(tuple) = data.cast::<PyTuple>() {
            self.application(tuple, depth)
        } else if let Ok(term) = data.cast::<Term>() {
            self.handle(term.get())
        } else if let Ok(value) = data.cast::<PyBool>() {
            // This comes before the integers, because in Python a bool is one.
            Ok((TermId::from_bool(value.is_true()), self.sort(place, Class::Bool)?))
        } else if data.is_instance_of::<PyInt>() {
            self.integer(data, place)
        } else if let Ok(text) = data.cast::<PyString>() {
            self.text(&text.to_cow()?, place)
        } else if let Ok(bytes) = data.cast::<PyBytes>() {
            let sort = self.sort(place, Class::Bytes)?;
            Ok((self.terms.lock().bytes(bytes.as_bytes()), sort))
        } else if let Ok(items) = data.cast::<PyList>() {
            self.list(items, place, depth)
        } else if let Ok(entries) = data.cast::<PyDict>() {
            self.map(entries, place, depth)
        } else if data.is_instance_of::<PySet>() || data.is_instance_of::<PyFrozenSet>() {
            self.set(data, place, depth)
        } else {
            self.other(data, place, depth)
        }
    }

    /// An object of a class that Ferrule doesn't know.
    fn other(
        &self,
        data: &Bound<'py, PyAny>,
        place: Option<SortId>,
        depth: u32,
    ) -> Result<Typed, Wrong> {
        let Some(default) = &self.default else {
            // NumPy's integers and the like say with __index__ that they are integers.
            if data.hasattr("__index__")? {
                return self.integer(data, place);
            }
            let class = data.get_type().qualname()?;
            return Err(wrong_type(format!("can't turn {class} into a term; see default=")));
        };
        let converted = default.call1((data,))?;
        if converted.is(data) {
            let class = data.get_type().qualname()?;
            return Err(wrong_type(format!("default= gave back the same object, a {class}")));
        }
        let term = self.convert(&converted, place, depth + 1)?;
        Ok((term, self.sort_of(term)))
    }

    fn sort_of(&self, term: TermId) -> SortId {
        self.terms.language.engine.definition().sort_of(&self.terms.lock(), term)
    }

    fn handle(&self, term: &Term) -> Result<Typed, Wrong> {
        if !Arc::ptr_eq(&term.terms.language, &self.terms.language) {
            return self.foreign(term);
        }
        let term = term.within(self.terms);
        Ok((term, self.sort_of(term)))
    }

    /// A term of another definition, if this one has the same constructors. So the input of an
    /// answer fits both languages.
    fn foreign(&self, term: &Term) -> Result<Typed, Wrong> {
        let text = term.to_kore();
        let definition = self.terms.language.engine.definition();
        let term = definition.parse_term(&mut self.terms.lock(), "<term>", &text);
        let term = term.map_err(|error| {
            wrong_type(format!("this term belongs to another definition: {}", error.message))
        })?;
        Ok((term, self.sort_of(term)))
    }

    /// A tuple is a constructor's name and its arguments.
    fn application(&self, data: &Bound<'py, PyTuple>, depth: u32) -> Result<Typed, Wrong> {
        let name = data.get_borrowed_item(0).ok();
        let Some(name) = name.as_ref().and_then(|name| name.cast::<PyString>().ok()) else {
            return Err(wrong_type("a tuple has to start with the name of a constructor"));
        };
        let name = name.to_cow()?;
        let symbol = self
            .terms
            .language
            .find(&name)
            .map_err(|message| Wrong::new(Problem::Value(message)))?;
        let args = data.iter().skip(1);
        let term = self.apply(symbol, args, depth, |index| format!("[{}]", index + 1))?;
        Ok((term, self.terms.language.engine.definition().symbol(symbol).result))
    }

    /// A constructor with its arguments. `name` is what errors call the one with this number.
    pub(crate) fn apply(
        &self,
        symbol: SymbolId,
        args: impl ExactSizeIterator<Item = Bound<'py, PyAny>>,
        depth: u32,
        name: impl Fn(usize) -> String,
    ) -> Result<TermId, Wrong> {
        let definition = self.terms.language.engine.definition();
        let declared = definition.symbol(symbol);
        let (needed, given) = (declared.args.len(), args.len());
        if needed != given {
            let constructor = readable(&declared.name);
            return Err(wrong_type(format!("{constructor} needs {needed} arguments, not {given}")));
        }
        let args = args.zip(&declared.args).enumerate().map(|(index, (arg, &sort))| {
            self.convert(&arg, Some(sort), depth + 1).map_err(|wrong| wrong.at(name(index)))
        });
        let args = args.collect::<Result<Vec<TermId>, Wrong>>()?;
        let term = definition.application(&mut self.terms.lock(), symbol, &args);
        term.map_err(|message| Wrong::new(Problem::Value(message)))
    }

    /// An integer, or a machine integer where only that can be.
    fn integer(&self, data: &Bound<'py, PyAny>, place: Option<SortId>) -> Result<Typed, Wrong> {
        let sort = self.sort(place, Class::Int)?;
        let value = match data.extract::<i64>() {
            Ok(small) => BigInt::from(small),
            Err(_) => data.extract::<BigInt>()?,
        };
        let SortKind::Bits(width) = self.terms.language.engine.definition().sort(sort).kind else {
            return Ok((self.terms.lock().int(&value), sort));
        };
        // Both readings of the bits are fine, and anything else is surely a mistake.
        if value.bits() > u64::from(width) || value < -(BigInt::from(1) << (width - 1)) {
            let message = format!("{value} doesn't fit into {width} bits");
            return Err(Wrong::new(Problem::Value(message)));
        }
        Ok((self.terms.lock().wrap(width, &value), sort))
    }

    /// A string, or a word such as an identifier where a string can't be.
    fn text(&self, text: &str, place: Option<SortId>) -> Result<Typed, Wrong> {
        let sort = self.sort(place, Class::Str)?;
        let mut store = self.terms.lock();
        Ok(match self.terms.language.engine.definition().sort(sort).kind {
            SortKind::String => (store.string(text), sort),
            _ => (store.token(sort, text), sort),
        })
    }

    fn list(
        &self,
        data: &Bound<'py, PyList>,
        place: Option<SortId>,
        depth: u32,
    ) -> Result<Typed, Wrong> {
        if let (Some(sort), Some(chain)) = (place, self.terms.language.places.chain(place)) {
            return Ok((self.chain(data, chain, depth)?, sort));
        }
        let (sort, inside) = self.collection(place, Class::List)?;
        let items = data.iter().enumerate().map(|(index, item)| {
            let item = self.convert(&item, Some(inside[0]), depth + 1);
            item.map_err(|wrong| wrong.at(format!("[{index}]")))
        });
        let items = items.collect::<Result<Vec<TermId>, Wrong>>()?;
        Ok((self.terms.lock().list(sort, &items), sort))
    }

    /// A list whose sort is made by the definition, such as `List{Exp, ","}`.
    fn chain(
        &self,
        data: &Bound<'py, PyList>,
        (cons, empty): (SymbolId, SymbolId),
        depth: u32,
    ) -> Result<TermId, Wrong> {
        let inside = self.terms.language.engine.definition().symbol(cons).args[0];
        let items = data.iter().enumerate().map(|(index, item)| {
            let item = self.convert(&item, Some(inside), depth + 1);
            item.map_err(|wrong| wrong.at(format!("[{index}]")))
        });
        let items = items.collect::<Result<Vec<TermId>, Wrong>>()?;
        let mut store = self.terms.lock();
        let end = store.app(empty, &[]);
        Ok(items.into_iter().rev().fold(end, |rest, item| store.app(cons, &[item, rest])))
    }

    fn set(
        &self,
        data: &Bound<'py, PyAny>,
        place: Option<SortId>,
        depth: u32,
    ) -> Result<Typed, Wrong> {
        let (sort, inside) = self.collection(place, Class::Set)?;
        let mut set = self.terms.lock().empty_set(sort);
        for item in data.try_iter()? {
            let item = item?;
            let term = self.convert(&item, Some(inside[0]), depth + 1);
            let term = term.map_err(|wrong| wrong.at(key(&item)))?;
            let mut store = self.terms.lock();
            let View::Set(items) = store.view(set) else { unreachable!("it stays a set") };
            set = store.insert_item(items, term);
        }
        Ok((set, sort))
    }

    fn map(
        &self,
        data: &Bound<'py, PyDict>,
        place: Option<SortId>,
        depth: u32,
    ) -> Result<Typed, Wrong> {
        let (sort, inside) = self.collection(place, Class::Dict)?;
        let mut map = self.terms.lock().empty_map(sort);
        for entry in data {
            let convert = |data, index: usize| {
                let term = self.convert(data, Some(inside[index]), depth + 1);
                term.map_err(|wrong| wrong.at(key(&entry.0)))
            };
            let (key, value) = (convert(&entry.0, 0)?, convert(&entry.1, 1)?);
            let mut store = self.terms.lock();
            let View::Map(entries) = store.view(map) else { unreachable!("it stays a map") };
            map = store.insert_entry(entries, key, value);
        }
        Ok((map, sort))
    }

    /// The sort of a collection, and the sorts of what it holds.
    fn collection(
        &self,
        place: Option<SortId>,
        class: Class,
    ) -> Result<(SortId, &[SortId]), Wrong> {
        let sort = self.sort(place, class)?;
        let definition = self.terms.language.engine.definition();
        let symbols = definition.sort(sort).kind.collection();
        let symbols = symbols.expect("only a collection fits these classes");
        Ok((sort, &definition.symbol(symbols.element).args))
    }

    /// The sort of a value, if only one fits.
    fn sort(&self, place: Option<SortId>, class: Class) -> Result<SortId, Wrong> {
        let name = |sort| self.terms.language.sort_name(sort);
        let class_name = class.name();
        Err(wrong_type(match (self.terms.language.places.fitting(place, class), place) {
            (Fitting::One(sort), _) => return Ok(sort),
            (Fitting::None, Some(place)) => format!("expected {}, not {class_name}", name(place)),
            (Fitting::None, None) => format!("this definition has no values like {class_name}"),
            (Fitting::Several(first, second), _) => {
                let (first, second) = (name(first), name(second));
                format!("{class_name} could mean {first} or {second} here; say it with token()")
            }
        }))
    }
}

/// How an error shows the key of a dict or the item of a set.
fn key(data: &Bound<'_, PyAny>) -> String {
    data.repr().map_or("[?]".to_owned(), |text| format!("[{text}]"))
}
