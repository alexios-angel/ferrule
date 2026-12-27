//! What every handle of one definition shares.

use crate::places::Places;
use ferrule_engine::Engine;
use ferrule_kore::{readable, readable_sort};
use ferrule_term::{SortId, Store, SymbolId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

/// New terms go to a new store when the current one holds this many bytes. A store is freed with
/// the last of its terms, so a program that builds terms all day needs no more room than this.
const FULL: usize = 16 << 20;

/// A store that handles share, and the definition of its terms.
pub(crate) struct Terms {
    pub(crate) language: Arc<Language>,
    store: Mutex<Store>,
}

thread_local! {
    /// The stores for terms that are built one at a time, for each definition. Every thread has its
    /// own, so that none has to wait for another.
    static CURRENT: RefCell<Vec<Weak<Terms>>> = const { RefCell::new(Vec::new()) };
}

impl Terms {
    pub(crate) fn new(language: &Arc<Language>, store: Store) -> Arc<Terms> {
        Arc::new(Terms { language: Arc::clone(language), store: Mutex::new(store) })
    }

    /// The store for a new term.
    pub(crate) fn current(language: &Arc<Language>) -> Arc<Terms> {
        CURRENT.with_borrow_mut(|stores| {
            stores.retain(|terms| terms.strong_count() > 0);
            let ours = |terms: &Weak<Terms>| {
                terms.upgrade().filter(|terms| Arc::ptr_eq(&terms.language, language))
            };
            if let Some(terms) = stores.iter().find_map(ours)
                && terms.lock().bytes_used() <= FULL
            {
                return terms;
            }
            stores.retain(|terms| ours(terms).is_none());
            let terms = Terms::new(language, language.store());
            stores.push(Arc::downgrade(&terms));
            terms
        })
    }

    /// Nobody may call into Python while a store is locked, since that could come back here and
    /// wait for itself.
    pub(crate) fn lock(&self) -> MutexGuard<'_, Store> {
        // Terms are only ever added, so a store is whole even if a thread has died in between.
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A definition that is ready to run.
pub(crate) struct Language {
    pub(crate) engine: Engine,
    /// The KORE it was read from, and the name of that file.
    pub(crate) file: String,
    pub(crate) text: String,
    /// The symbols by the names that their author gave them.
    names: HashMap<String, SymbolId>,
    /// The sorts that Python data gets.
    pub(crate) places: Places,
}

/// The definitions in use. The same text gives the same definition, so terms that were made in two
/// places, or that come out of a pickle, can be equal.
static KNOWN: Mutex<Vec<Weak<Language>>> = Mutex::new(Vec::new());

impl Language {
    /// The definition in a KORE text. Other threads that load one wait for this one, which must
    /// not hold on to the interpreter.
    pub(crate) fn load<E>(
        file: &str,
        text: &str,
        compile: impl FnOnce() -> Result<Engine, E>,
    ) -> Result<Arc<Language>, E> {
        let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
        known.retain(|language| language.strong_count() > 0);
        let same = |language: &Arc<Language>| language.file == file && language.text == text;
        if let Some(language) = known.iter().filter_map(Weak::upgrade).find(same) {
            return Ok(language);
        }
        let engine = compile()?;
        let symbols = (0..).map(SymbolId).zip(&engine.definition().symbols);
        let names = symbols.map(|(id, symbol)| (readable(&symbol.name), id)).collect();
        let places = Places::new(engine.definition());
        let language = Arc::new(Language {
            engine,
            file: file.to_owned(),
            text: text.to_owned(),
            names,
            places,
        });
        known.push(Arc::downgrade(&language));
        Ok(language)
    }

    /// An empty store for terms of this definition.
    pub(crate) fn store(&self) -> Store {
        Store::above(Arc::clone(&self.engine.definition().store))
    }

    /// The constructor or function with this name, or what to say if there is none.
    pub(crate) fn find(&self, name: &str) -> Result<SymbolId, String> {
        let found = self.names.get(name).copied();
        found.ok_or_else(|| format!("the definition has no constructor called {name:?}"))
    }

    /// The names that Python code can use.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.names.keys().map(String::as_str)
    }

    pub(crate) fn sort_name(&self, sort: SortId) -> String {
        readable_sort(&self.engine.definition().sort(sort).name)
    }
}
