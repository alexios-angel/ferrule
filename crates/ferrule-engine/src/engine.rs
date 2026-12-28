//! A definition whose rules are compiled.

use crate::code::Code;
use crate::compile::{Compiler, Goal, Refusal};
use crate::parts::{name, number};
use ferrule_kore::{Definition, SortKind};
use ferrule_term::{SortId, SymbolId};
use std::collections::HashMap;
use std::sync::OnceLock;

/// A definition whose rules are compiled. It never changes, so threads can share it.
pub struct Engine {
    definition: Definition,
    pub(crate) code: Code,
    /// The rewrite rules once more, so that all of them are tried. Only a search needs that.
    search: OnceLock<Result<Code, Refusal>>,
    names: Vec<String>,
    by_name: HashMap<String, SymbolId>,
    /// For each symbol, the sort of its result, and the width if that is a machine integer.
    results: Vec<(SortId, u32)>,
}

impl Engine {
    /// Compiles the rules of a definition.
    pub fn new(definition: Definition) -> Result<Engine, Refusal> {
        let code = Compiler::compile(&definition, Goal::Step)?;
        let symbols = (0..number(definition.symbols.len())).map(SymbolId);
        let names: Vec<String> = symbols.clone().map(|symbol| name(&definition, symbol)).collect();
        let by_name = names.iter().cloned().zip(symbols).collect();
        let result = |symbol: &ferrule_kore::Symbol| match definition.sort(symbol.result).kind {
            SortKind::Bits(width) => (symbol.result, width),
            _ => (symbol.result, 0),
        };
        let results = definition.symbols.iter().map(result).collect();
        Ok(Engine { definition, code, search: OnceLock::new(), names, by_name, results })
    }

    /// The definition that this runs.
    pub fn definition(&self) -> &Definition {
        &self.definition
    }

    /// The name of each symbol, by its number.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// The name of a symbol, as its author knows it.
    pub fn name(&self, symbol: SymbolId) -> &str {
        &self.names[symbol.0 as usize]
    }

    /// The symbol with this name, if there is one.
    pub fn find(&self, name: &str) -> Option<SymbolId> {
        self.by_name.get(name).copied()
    }

    pub(crate) fn result(&self, symbol: SymbolId) -> (SortId, u32) {
        self.results[symbol.0 as usize]
    }

    pub(crate) fn is_and(&self, symbol: SymbolId) -> bool {
        self.definition
            .symbol(symbol)
            .hook
            .as_deref()
            .is_some_and(|hook| hook.starts_with("BOOL.and"))
    }

    /// The code that finds every rule that fits.
    pub(crate) fn every_rule(&self) -> Result<&Code, Refusal> {
        let compile = || Compiler::compile(&self.definition, Goal::AllSteps);
        self.search.get_or_init(compile).as_ref().map_err(Refusal::clone)
    }
}
