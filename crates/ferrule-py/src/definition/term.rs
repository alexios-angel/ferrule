//! The handle to a term.

use super::Definition;
use crate::language::{Language, Terms};
use ferrule_term::{Store, TermId, View};
use num_bigint::BigInt;
use pyo3::exceptions::PyValueError;
use pyo3::inspect::{PyStaticConstant, PyStaticExpr};
use pyo3::prelude::*;
use pyo3::types::PyTuple;
use pyo3::{PyTypeInfo, type_hint_identifier, type_hint_subscript};
use std::collections::{HashMap, HashSet};
use std::fmt::{self, Write};
use std::hash::{BuildHasherDefault, DefaultHasher, Hash, Hasher};
use std::sync::Arc;

/// `repr` shows this many bytes of a term at most.
const SHOWN: usize = 200;

/// A piece of a program or of a configuration.
///
/// It is a handle to a term that never changes. Terms can be compared, hashed, pickled and taken
/// apart: `match term: case Term("INT_ADD", (out, a, b)): ...`
#[pyclass(frozen, eq, hash, module = "ferrule")]
pub(crate) struct Term {
    pub(crate) terms: Arc<Terms>,
    id: TermId,
}

impl PartialEq for Term {
    fn eq(&self, other: &Term) -> bool {
        if !Arc::ptr_eq(&self.terms.language, &other.terms.language) {
            return false;
        }
        if Arc::ptr_eq(&self.terms, &other.terms) {
            return self.id == other.id;
        }
        // Two stores number their terms differently, but the hash of a term is the same in both.
        self.content_hash() == other.content_hash() && {
            let (mut store, term) = self.copy();
            term == other.copy_to(&mut store)
        }
    }
}

impl Eq for Term {}

impl Hash for Term {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.content_hash().hash(state);
    }
}

/// Gives a set or a dict the same order in every run.
type Fixed = BuildHasherDefault<DefaultHasher>;

/// What Python gets as the value of a term.
#[derive(IntoPyObject)]
enum Value {
    Bool(bool),
    Int(BigInt),
    Text(String),
    Bytes(Vec<u8>),
    List(Vec<Term>),
    Set(HashSet<Term, Fixed>),
    Map(HashMap<Term, Term, Fixed>),
}

/// The arguments of a term: a tuple, because a term doesn't change.
struct Args(Vec<Term>);

impl<'py> IntoPyObject<'py> for Args {
    type Target = PyTuple;
    type Output = Bound<'py, PyTuple>;
    type Error = PyErr;
    const OUTPUT_TYPE: PyStaticExpr = type_hint_subscript!(
        type_hint_identifier!("builtins", "tuple"),
        Term::TYPE_HINT,
        PyStaticExpr::Constant { value: PyStaticConstant::Ellipsis }
    );

    fn into_pyobject(self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.0)
    }
}

/// Text that stops growing at some length.
struct Short(String);

impl Write for Short {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if self.0.len() + text.len() <= SHOWN {
            return self.0.write_str(text);
        }
        let fits = text.char_indices().take_while(|(at, _)| self.0.len() + at < SHOWN);
        let fits: String = fits.map(|(_, character)| character).collect();
        write!(self.0, "{fits}...")?;
        // An error ends the printing, however large the term is.
        Err(fmt::Error)
    }
}

impl Term {
    pub(crate) fn new(terms: &Arc<Terms>, id: TermId) -> Term {
        Term { terms: Arc::clone(terms), id }
    }

    /// Handles to terms from the store of a question, which is thrown away with everything else.
    pub(crate) fn keep(language: &Arc<Language>, store: &Store, ids: Vec<TermId>) -> Vec<Term> {
        let mut own = language.definition().new_store();
        let ids = own.import(store, ids);
        let terms = Terms::new(language, own);
        ids.into_iter().map(|id| Term::new(&terms, id)).collect()
    }

    /// The term in a new store, where a question about it can leave whatever it makes.
    pub(crate) fn copy(&self) -> (Store, TermId) {
        let mut store = self.terms.language.definition().new_store();
        let term = self.copy_to(&mut store);
        (store, term)
    }

    /// Adds the term to another store of its definition.
    pub(crate) fn copy_to(&self, store: &mut Store) -> TermId {
        store.import(&self.terms.lock(), [self.id])[0]
    }

    /// The number of the term in this store, to which it is copied if it is in another one.
    pub(crate) fn within(&self, terms: &Arc<Terms>) -> TermId {
        if Arc::ptr_eq(&self.terms, terms) {
            return self.id;
        }
        // Only one store is locked at a time, so no two threads can wait for each other.
        let (store, term) = self.copy();
        terms.lock().import(&store, [term])[0]
    }

    fn content_hash(&self) -> u64 {
        self.terms.lock().hash(self.id)
    }

    fn sibling(&self, id: TermId) -> Term {
        Term::new(&self.terms, id)
    }

    fn siblings<T: FromIterator<Term>>(&self, terms: Vec<TermId>) -> T {
        terms.into_iter().map(|term| self.sibling(term)).collect()
    }
}

#[pymethods]
impl Term {
    #[classattr]
    fn __match_args__() -> (&'static str, &'static str) {
        ("name", "args")
    }

    /// The name of the constructor or function, or `None` for a plain value.
    #[getter]
    fn name(&self) -> Option<String> {
        let View::App { symbol, .. } = self.terms.lock().view(self.id) else { return None };
        Some(self.terms.language.engine().name(symbol).to_owned())
    }

    /// The arguments. A plain value has none.
    #[getter]
    fn args(&self) -> Args {
        let args = match self.terms.lock().view(self.id) {
            View::App { args, .. } => args.to_owned(),
            _ => Vec::new(),
        };
        Args(self.siblings(args))
    }

    /// A plain value as Python data. A machine integer is read as unsigned, and a word of the
    /// language is a str. An application of a constructor has no value.
    #[getter]
    fn value(&self) -> Option<Value> {
        let store = self.terms.lock();
        Some(match store.view(self.id) {
            View::App { .. } | View::Unknown { .. } => return None,
            View::Bool(value) => Value::Bool(value),
            View::Int(value) => Value::Int(value.to_big().into_owned()),
            View::Bits(value) => Value::Int(value.unsigned().into()),
            View::String(text) => Value::Text(text.to_owned()),
            View::Bytes(bytes) => Value::Bytes(bytes.to_owned()),
            View::Token { text, .. } => match store.view(text) {
                View::String(text) => Value::Text(text.to_owned()),
                _ => unreachable!("a word is text"),
            },
            View::List { items, .. } => {
                Value::List(items.iter().map(|&item| self.sibling(item)).collect())
            }
            View::Set(set) => {
                let items = store.items(set);
                drop(store);
                // Building the set asks for hashes, and each one locks the store.
                Value::Set(self.siblings(items))
            }
            View::Map(map) => {
                let entries = store.entries(map).into_iter();
                drop(store);
                Value::Map(entries.map(|(a, b)| (self.sibling(a), self.sibling(b))).collect())
            }
        })
    }

    /// Every part with this constructor, such as a cell of a configuration. The outer ones come
    /// first, and equal ones only once.
    ///
    /// >>> c = Definition.builtin("tree", language="c")
    /// >>> c.parse("(a + 1) * (b + 2)", "Exp").findall("add")
    /// [<Term a + 1>, <Term b + 2>]
    fn findall(&self, name: &str) -> PyResult<Vec<Term>> {
        let symbol = self.terms.language.find(name).map_err(PyValueError::new_err)?;
        let store = self.terms.lock();
        let (mut seen, mut terms) = (HashSet::from([self.id]), vec![self.id]);
        let mut next = 0;
        while let Some(&term) = terms.get(next) {
            terms.extend(store.parts(term).into_iter().filter(|&part| seen.insert(part)));
            next += 1;
        }
        terms.retain(
            |&term| matches!(store.view(term), View::App { symbol: one, .. } if one == symbol),
        );
        Ok(self.siblings(terms))
    }

    /// The name of the smallest sort that the term belongs to.
    #[getter]
    fn sort(&self) -> String {
        let sort = self.terms.language.definition().sort_of(&self.terms.lock(), self.id);
        self.terms.language.sort_name(sort)
    }

    /// The definition that the term belongs to.
    #[getter]
    fn definition(&self) -> Definition {
        Definition(Arc::clone(&self.terms.language))
    }

    /// The term as KORE, the text format of the K framework.
    ///
    /// >>> print(Definition.builtin("pcode").const(1, 4).to_kore())
    /// Lblconst{}(\dv{SortInt{}}("1"), \dv{SortInt{}}("4"))
    pub(crate) fn to_kore(&self) -> String {
        self.terms.language.definition().print(&self.terms.lock(), self.id).to_string()
    }

    /// The term in the syntax of its language. If the definition was loaded from KORE, nobody knows
    /// that, and this is KORE too.
    fn __str__(&self) -> String {
        self.terms.language.show(&self.terms.lock(), self.id)
    }

    fn __repr__(&self) -> String {
        let mut short = Short(String::new());
        let store = self.terms.lock();
        // The only error is that the text got too long, and then it says so itself.
        let _ = write!(short, "{}", self.terms.language.show(&store, self.id));
        format!("<Term {}>", short.0)
    }

    /// Lets `pickle` and `copy` make the term again from its definition and its KORE.
    fn __reduce__<'py>(slf: &Bound<'py, Self>) -> PyResult<(Bound<'py, PyAny>, (String,))> {
        let definition = Bound::new(slf.py(), slf.get().definition())?;
        Ok((definition.getattr("parse_kore")?, (slf.get().to_kore(),)))
    }
}
