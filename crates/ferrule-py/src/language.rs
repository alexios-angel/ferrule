//! What every handle of one definition shares.

use crate::answers::Answers;
use crate::places::Places;
use ferrule_engine::Engine;
use ferrule_front::Compiled;
use ferrule_kore::{readable, readable_sort};
use ferrule_term::{SortId, Store, SymbolId, TermId};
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

/// What a definition was read from.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Source {
    /// The names of its files and their text. The first one asks for the others.
    pub(crate) files: Vec<(String, String)>,
    /// The main module, if it was named.
    pub(crate) main: Option<String>,
}

/// A definition that is ready to run.
pub(crate) struct Language {
    pub(crate) engine: Engine,
    pub(crate) source: Source,
    /// How programs are written, unless the definition came as KORE.
    // ponytail: threads that parse in one language wait for each other. Programs of any size arrive
    // as data, so give each thread its own if this ever shows up in a profile.
    syntax: Option<Mutex<Compiled>>,
    /// The symbols by the names that their author gave them.
    names: HashMap<String, SymbolId>,
    /// The sorts that Python data gets.
    pub(crate) places: Places,
    pub(crate) answers: Mutex<Answers>,
}

/// The definitions in use. The same text gives the same definition, so terms that were made in two
/// places, or that come out of a pickle, can be equal.
static KNOWN: Mutex<Vec<Weak<Language>>> = Mutex::new(Vec::new());

impl Language {
    /// The definition from this source, with its syntax if that is known. Other threads that load
    /// one wait for this one, which must not hold on to the interpreter.
    pub(crate) fn load<E>(
        source: Source,
        syntax: Option<Compiled>,
        compile: impl FnOnce(&Source, Option<&Compiled>) -> Result<Engine, E>,
    ) -> Result<Arc<Language>, E> {
        let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
        known.retain(|language| language.strong_count() > 0);
        // KORE and a .k file can't be mixed up, as no text is both.
        let same = |language: &Arc<Language>| language.source == source;
        if let Some(language) = known.iter().filter_map(Weak::upgrade).find(same) {
            return Ok(language);
        }
        let engine = compile(&source, syntax.as_ref())?;
        let symbols = (0..).map(SymbolId).zip(&engine.definition().symbols);
        let names = symbols.map(|(id, symbol)| (readable(&symbol.name), id)).collect();
        let places = Places::new(engine.definition());
        let (syntax, answers) = (syntax.map(Mutex::new), Mutex::default());
        let language = Arc::new(Language { engine, source, syntax, names, places, answers });
        known.push(Arc::downgrade(&language));
        Ok(language)
    }

    /// The syntax of programs. As for a store, nobody may call into Python while it is locked.
    pub(crate) fn syntax(&self) -> Option<MutexGuard<'_, Compiled>> {
        // Reading a program changes nothing that a dead thread could have left half done.
        Some(self.syntax.as_ref()?.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The term in the syntax of the language, or as KORE if that isn't known.
    pub(crate) fn show(&self, store: &Store, term: TermId) -> String {
        let definition = self.engine.definition();
        match self.syntax() {
            Some(syntax) => syntax.show(definition, store, term),
            None => definition.print(store, term).to_string(),
        }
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
