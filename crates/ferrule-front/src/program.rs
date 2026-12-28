//! A compiled definition, and how it reads programs.

use crate::cells::Cells;
use crate::emit::Emitter;
use crate::grammar::{Grammar, Slot};
use crate::language::{Language, Order, SortId};
use crate::macros::Macros;
use crate::show::{Shapes, Writer};
use crate::source::{Place, Sources};
use crate::tree::Reader;
use crate::typing::Typer;
use ferrule_kore::{Definition, Error};
use ferrule_term::{Store, TermId};
use std::collections::HashSet;

/// A definition as KORE, with the parser for its programs.
pub struct Compiled {
    pub(crate) kore: String,
    pub(crate) language: Language,
    pub(crate) grammar: Grammar,
    pub(crate) order: Order,
    pub(crate) macros: Macros,
    /// The sort of whole programs.
    pub(crate) start: SortId,
    pub(crate) shapes: Shapes,
    /// The files it was read from, with their text.
    pub(crate) files: Vec<(String, String)>,
}

impl Compiled {
    /// The definition in KORE.
    pub fn kore(&self) -> &str {
        &self.kore
    }

    /// The files that the definition was read from, with their text. The first is the one that
    /// was asked for.
    pub fn files(&self) -> &[(String, String)] {
        &self.files
    }

    /// The sort of whole programs, as KORE calls it.
    pub fn program_sort(&self) -> String {
        Emitter { language: &self.language, order: &self.order }.sort(self.start)
    }

    /// The term in the syntax of the language. The definition is the one that [`Compiled::kore`]
    /// gives when it is loaded.
    pub fn show(&self, definition: &Definition, store: &Store, term: TermId) -> String {
        let Compiled { language, grammar, order, shapes, .. } = self;
        Writer { language, grammar, order, shapes, definition, store }.whole(term)
    }

    /// Reads a program, or a term of the sort that is given, and writes it as a KORE term.
    ///
    /// # Errors
    ///
    /// If the text doesn't belong to the language, or can be read in several ways.
    pub fn parse(&self, file: &str, text: &str, sort: Option<&str>) -> Result<String, Error> {
        let mut sources = Sources::default();
        sources.add(file, text.to_owned());
        let result = self.read(text, sort);
        result.map_err(|(place, message)| sources.error(place, message))
    }

    fn read(&self, text: &str, sort: Option<&str>) -> Result<String, (Place, String)> {
        let start = Place::default();
        let named = |name| match self.language.find_sort(name) {
            Some(sort) if self.grammar.has(Slot::Sort(sort)) => Ok(sort),
            // Only rules see what is in the other modules.
            Some(_) => Err(format!("the module with the syntax of programs has no '{name}'")),
            None => Err(format!("unknown sort '{name}'")),
        };
        let sort = sort.map_or(Ok(self.start), named).map_err(|message| (start, message))?;
        let language = &self.language;
        let grammar = &self.grammar;
        let overloads: HashSet<_> = language.overloads(&grammar.order).into_iter().collect();
        let ways = Reader { language, grammar, overloads: &overloads }.read(
            start,
            text,
            Slot::Sort(sort),
            true,
        )?;
        let no_cells = Cells { list: Vec::new() };
        let typer = Typer { language, grammar, cells: &no_cells, overloads: &overloads };
        let term = typer.choose(&ways, Some(sort))?.body;
        let term = self.macros.expand(language, &self.order, term);
        Emitter { language, order: &self.order }
            .term(&term, SortId::ITEM)
            .map_err(|message| (start, message))
    }
}
