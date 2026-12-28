//! What every handle of one definition shares.

use crate::known::Known;
use crate::places::Places;
use ferrule_engine::Engine;
use ferrule_front::Compiled;
use ferrule_kore::{Definition, readable_sort};
use ferrule_language::Error;
use ferrule_term::{SortId, Store, SymbolId, TermId};
use std::cell::RefCell;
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
            let terms = Terms::new(language, language.definition().new_store());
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
    /// Runs, reads and prints programs.
    ready: ferrule_language::Language,
    pub(crate) source: Source,
    /// The sorts that Python data gets.
    pub(crate) places: Places,
    known: Mutex<Known>,
}

/// The definitions in use. The same text gives the same definition, so terms that were made in two
/// places, or that come out of a pickle, can be equal.
static LOADED: Mutex<Vec<Weak<Language>>> = Mutex::new(Vec::new());

impl Language {
    /// The definition from this source, which is KORE if it has no syntax. Other threads that load
    /// one wait for this one, which must not hold on to the interpreter.
    pub(crate) fn load(source: Source, syntax: Option<Compiled>) -> Result<Arc<Language>, Error> {
        let mut loaded = LOADED.lock().unwrap_or_else(PoisonError::into_inner);
        loaded.retain(|language| language.strong_count() > 0);
        // KORE and a .k file can't be mixed up, as no text is both.
        let same = |language: &Arc<Language>| language.source == source;
        if let Some(language) = loaded.iter().filter_map(Weak::upgrade).find(same) {
            return Ok(language);
        }
        let ready = match syntax {
            Some(syntax) => ferrule_language::Language::new(syntax)?,
            None => {
                let (file, text) = &source.files[0];
                ferrule_language::Language::from_kore(file, text)?
            }
        };
        let definition = ready.engine.definition();
        let places = Places::new(definition);
        let known = Mutex::new(Known::new(definition.new_store()));
        let language = Arc::new(Language { ready, source, places, known });
        loaded.push(Arc::downgrade(&language));
        Ok(language)
    }

    /// The answers that were given so far. As with a store, nobody may call into Python while they
    /// are locked.
    pub(crate) fn known(&self) -> MutexGuard<'_, Known> {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if known.is_full() {
            *known = Known::new(self.definition().new_store());
        }
        known
    }

    pub(crate) fn engine(&self) -> &Engine {
        &self.ready.engine
    }

    pub(crate) fn definition(&self) -> &Definition {
        self.ready.engine.definition()
    }

    /// How programs are written, unless the definition came as KORE.
    pub(crate) fn syntax(&self) -> Option<&Compiled> {
        self.ready.syntax.as_deref()
    }

    /// The sort of whole programs, which KORE doesn't say.
    pub(crate) fn program_sort(&self) -> Option<SortId> {
        self.definition().find_sort(&self.syntax()?.program_sort())
    }

    /// The term in the syntax of the language, or as KORE if that isn't known.
    pub(crate) fn show(&self, store: &Store, term: TermId) -> String {
        self.ready.show(store, term)
    }

    /// The constructor or function with this name, or what to say if there is none.
    pub(crate) fn find(&self, name: &str) -> Result<SymbolId, String> {
        let missing = || {
            let missing = format!("the definition has no constructor called {name:?}");
            // Without `symbol(…)`, K makes a name from the syntax, the module and the sorts.
            let is_longer = |other: &&String| {
                other.strip_prefix(name).is_some_and(|rest| rest.starts_with(['(', '_']))
            };
            match self.engine().names().iter().find(is_longer) {
                Some(longer) => format!(
                    "{missing}, only {longer:?}. With symbol({name}) behind its syntax, it is called {name:?}"
                ),
                None => missing,
            }
        };
        self.engine().find(name).ok_or_else(missing)
    }

    pub(crate) fn sort_name(&self, sort: SortId) -> String {
        readable_sort(&self.definition().sort(sort).name)
    }
}
