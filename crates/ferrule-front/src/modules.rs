//! Finds the modules of a definition, and what each of them sees.

use crate::outer::{Import, Module};
use crate::parser::parse;
use crate::source::{Place, Problem, Sources, problem};
use ferrule_kore::Error;
use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::Path;

/// The modules that K brings along, in a file of our own.
const LIBRARY: &str = include_str!("library.k");

/// Gives the text of a file.
pub(crate) type ReadFile<'r> = dyn Fn(&str) -> io::Result<String> + 'r;

/// Every module that the main module needs.
pub(crate) struct Modules {
    pub(crate) list: Vec<Module>,
    names: HashMap<String, usize>,
}

impl Modules {
    /// Reads a file, the ones that it requires, and the library.
    pub(crate) fn read(
        sources: &mut Sources,
        name: &str,
        text: String,
        read: &ReadFile,
    ) -> Result<Modules, Error> {
        let mut all = Vec::new();
        // Errors name the first file after the library where they have no better place.
        let mut open = vec![sources.add("library.k", LIBRARY.to_owned()), sources.add(name, text)];
        while let Some(file) = open.pop() {
            let parsed = parse(file, sources.text(file));
            let parsed = parsed.map_err(|(place, message)| sources.error(place, message))?;
            all.extend(parsed.modules);
            for (place, path) in parsed.requires {
                open.extend(require(sources, place, &path, read)?);
            }
        }
        let mut modules = Modules { list: Vec::new(), names: HashMap::new() };
        for module in all {
            if let Some(first) = modules.names.insert(module.name.clone(), modules.list.len()) {
                let name = module.name;
                // The library is read last, and nobody can change it. So the other place is shown.
                return Err(match module.place.file {
                    0 => sources.error(
                        modules.list[first].place,
                        format!("the library has a module '{name}' too: choose another name"),
                    ),
                    _ => sources.error(module.place, format!("the module '{name}' is there twice")),
                });
            }
            modules.list.push(module);
        }
        Ok(modules)
    }

    pub(crate) fn find(&self, name: &str) -> Option<usize> {
        self.names.get(name).copied()
    }

    /// Leaves out every module that these don't need.
    pub(crate) fn keep(&mut self, roots: &[usize]) -> Result<(), Problem> {
        let mut needed: BTreeSet<usize> = BTreeSet::new();
        let mut open = roots.to_vec();
        while let Some(module) = open.pop() {
            if needed.insert(module) {
                let imports = self.list[module].imports();
                open.extend(
                    imports.map(|import| self.imported(import)).collect::<Result<Vec<_>, _>>()?,
                );
                open.extend(self.for_programs(module));
            }
        }
        let mut index = 0;
        self.list.retain(|_| {
            index += 1;
            needed.contains(&(index - 1))
        });
        let names = self.list.iter().enumerate();
        self.names = names.map(|(index, module)| (module.name.clone(), index)).collect();
        Ok(())
    }

    fn imported(&self, import: &Import) -> Result<usize, Problem> {
        match self.find(&import.name) {
            Some(found) => Ok(found),
            None => problem(import.place, format!("unknown module '{}'", import.name)),
        }
    }

    /// The module with the syntax that only programs have, such as the names of variables. In a
    /// rule, such a name would look like a variable of the rule.
    fn for_programs(&self, module: usize) -> Option<usize> {
        self.find(&format!("{}-PROGRAM-PARSING", self.list[module].name))
    }

    /// The modules whose sentences a module sees, itself included.
    pub(crate) fn visible(&self, module: usize, in_program: bool) -> BTreeSet<usize> {
        let mut found = BTreeSet::new();
        let mut open = vec![module];
        while let Some(next) = open.pop() {
            if !found.insert(next) {
                continue;
            }
            let imports = self.list[next].imports();
            let imports = imports.filter(|import| import.public || next == module);
            open.extend(imports.filter_map(|import| self.find(&import.name)));
            if in_program {
                open.extend(self.for_programs(next));
            }
        }
        found
    }
}

/// Reads a file that another one asks for. K's own files are in the library.
fn require(
    sources: &mut Sources,
    place: Place,
    path: &str,
    read: &ReadFile,
) -> Result<Option<u32>, Error> {
    if ["domains", "prelude", "kast"].iter().any(|name| path.strip_suffix(".md") == Some(name)) {
        return Ok(None);
    }
    let from = Path::new(&sources.files[place.file as usize].name);
    let full = from.parent().unwrap_or(Path::new("")).join(path);
    let name = full.to_string_lossy().into_owned();
    if !path.ends_with(".k") {
        return Err(sources.error(place, "only files that end in .k are supported"));
    }
    if sources.files.iter().any(|source| source.name == name) {
        return Ok(None);
    }
    let text = read(&name);
    let text = text.map_err(|error| sources.error(place, format!("{name}: {error}")))?;
    Ok(Some(sources.add(&name, text)))
}
