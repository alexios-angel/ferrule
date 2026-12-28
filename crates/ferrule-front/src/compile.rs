//! Compiles a definition, one step after the other.

mod configuration;
mod rules;

use crate::cells::Cells;
use crate::emit::Emitter;
use crate::grammar::{Grammar, Slot};
use crate::language::{Kind, Language, Order, ProductionId, SortId};
use crate::modules::Modules;
use crate::outer::Sentence;
use crate::program::Compiled;
use crate::show::Shapes;
use crate::source::{Place, Problem, Sources, problem};
use crate::tree::Reader;
use crate::typing::{Typed, Typer};
use ferrule_kore::Error;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::{fs, io};

/// The module for the rules that Ferrule adds.
const ADDED: &str = "FERRULE-ADDED";

/// Compiles the text of a `.k` file. The main module is the one with the name of the file in
/// capitals, unless it is given. The syntax of programs is in the module with `-SYNTAX` behind that
/// name, if there is one.
///
/// # Errors
///
/// If something in the file is wrong or not supported. The error says where.
pub fn compile(file: &str, text: &str, main: Option<&str>) -> Result<Compiled, Error> {
    compile_with(file, text, main, |name| fs::read_to_string(name))
}

/// Like [`compile`], but gets the files that `requires` names from this function.
///
/// # Errors
///
/// The same.
pub fn compile_with(
    file: &str,
    text: &str,
    main: Option<&str>,
    read: impl Fn(&str) -> io::Result<String>,
) -> Result<Compiled, Error> {
    let mut sources = Sources::default();
    let modules = Modules::read(&mut sources, file, text.to_owned(), &read)?;
    // The library comes first, and what Ferrule writes itself is added later.
    let files = sources.files[1..].iter().map(|file| (file.name.clone(), file.text.clone()));
    let files = files.collect();
    match Compiler::new(&mut sources, modules, file, main).and_then(Compiler::run) {
        Ok(compiled) => Ok(Compiled { files, ..compiled }),
        Err((place, message)) => Err(sources.error(place, message)),
    }
}

struct Compiler<'s> {
    sources: &'s mut Sources,
    modules: Modules,
    main: usize,
    syntax: usize,
    language: Language,
    cells: Cells,
}

impl<'s> Compiler<'s> {
    fn new(
        sources: &'s mut Sources,
        mut modules: Modules,
        file: &str,
        main: Option<&str>,
    ) -> Result<Compiler<'s>, Problem> {
        let stem = Path::new(file).file_stem().unwrap_or_default().to_string_lossy().to_uppercase();
        let main = main.unwrap_or(&stem).to_owned();
        // The library is file 0, and this is the next one.
        let start = Place { file: 1, at: 0 };
        // The library may have a module of this name, but that isn't the language that is asked for.
        let own = modules.find(&main).filter(|&index| modules.list[index].place.file != 0);
        let Some(index) = own else {
            return problem(
                start,
                format!("there is no module '{main}': say which is the main one"),
            );
        };
        let syntax = modules.find(&format!("{main}-SYNTAX")).unwrap_or(index);
        let names = [index, syntax].map(|index| modules.list[index].name.clone());
        // Every configuration needs these, whether or not the definition imports them.
        let library = ["MAP", "INT", "BOOL", "K-IO"].map(|name| modules.find(name));
        modules.keep(&[&[index, syntax][..], &library.map(Option::unwrap)].concat())?;
        let [main, syntax] = names.map(|name| modules.find(&name).expect("it was kept"));
        let language = Language::new(&modules)?;
        let cells = Cells { list: Vec::new() };
        Ok(Compiler { sources, modules, main, syntax, language, cells })
    }

    fn run(mut self) -> Result<Compiled, Problem> {
        self.add_configuration()?;
        if let Some(found) = self.language.undeclared() {
            return Err(found);
        }
        let order = self.whole_order();
        let (macros, rules) = self.all_rules(&order)?;
        let emitter = Emitter { language: &self.language, order: &order };
        let kore = emitter.definition(&self.cells, &rules, self.sources)?;
        Ok(Compiled {
            kore,
            grammar: self.program_grammar()?,
            start: self.start_sort(),
            shapes: Shapes::new(&self.language, &self.cells),
            language: self.language,
            order,
            macros,
            files: Vec::new(),
        })
    }

    fn program_grammar(&self) -> Result<Grammar, Problem> {
        let visible = self.modules.visible(self.syntax, true);
        Grammar::for_programs(&self.language, &self.sentences(&visible), &visible)
    }

    fn sentences(&self, visible: &BTreeSet<usize>) -> Vec<&Sentence> {
        visible.iter().flat_map(|&module| &self.modules.list[module].sentences).collect()
    }

    /// Which sorts belong to which, with every module taken together.
    fn whole_order(&self) -> Order {
        let subsorts = self.language.productions.iter().filter_map(|production| {
            let Kind::Subsort(small) = production.kind else { return None };
            Some((small, production.sort))
        });
        Order::new(self.language.sorts.len(), subsorts)
    }

    /// Reads one text with the grammar of a module.
    fn read(
        &self,
        grammar: &Grammar,
        place: Place,
        text: &str,
        slot: Slot,
        expected: Option<SortId>,
    ) -> Result<Typed, Problem> {
        let overloads: HashSet<(ProductionId, ProductionId)> =
            self.language.overloads(&grammar.order).into_iter().collect();
        let cells = &self.cells;
        let language = &self.language;
        let reader = Reader { language, grammar, overloads: &overloads };
        let ways = reader.read(place, text, slot, false)?;
        Typer { language, grammar, cells, overloads: &overloads }.choose(&ways, expected)
    }
}
