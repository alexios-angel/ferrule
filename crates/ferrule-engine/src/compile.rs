//! Compiles a definition: a decision tree for each function, and one for the rewrite rules.

use crate::code::{Code, Function, Instruction, Pc, Table};
use crate::condition::{SortTests, tested_sort};
use crate::expression::{Expression, Finished};
use crate::outline::Outline;
use crate::rows::Source;
use crate::tree::{Goal, Tree};
use ferrule_builtins::Builtin;
use ferrule_kore::{CollectionSymbols, Definition, Origin, Role, Rule, RuleKind, readable};
use ferrule_term::{SortId, Store, SymbolId, TermId, View};
use std::collections::BTreeMap;
use std::fmt::{self, Display, Formatter};

/// A part of a definition that can't be compiled.
#[derive(Clone, Debug)]
pub struct Refusal {
    /// Where the author wrote it.
    pub origin: Origin,
    /// What is wrong with it.
    pub message: String,
}

impl Display for Refusal {
    fn fmt(&self, out: &mut Formatter) -> fmt::Result {
        let Origin { file, line } = &self.origin;
        write!(out, "{file}:{line}: {}", self.message)
    }
}

impl std::error::Error for Refusal {}

/// How an application of a symbol is computed.
#[derive(Clone, Copy)]
pub(crate) enum Way {
    /// It is a piece of data, so there is nothing to compute.
    Build,
    Builtin(&'static Builtin),
    /// By its rules, which are the function with this number.
    Rules(u32),
    /// Not at all. That only matters when a run gets there.
    Missing,
}

/// The parts that a collection is written with.
#[derive(Clone, Copy)]
pub(crate) enum Part {
    /// An item of a list or a set, or a key and its value.
    Element(TermId, Option<TermId>),
    /// Another collection.
    Collection(TermId),
}

pub(crate) struct Compiler<'d> {
    pub(crate) definition: &'d Definition,
    pub(crate) sort_tests: SortTests,
    pub(crate) code: Code,
}

impl<'d> Compiler<'d> {
    /// Compiles every function, and the rewrite rules for one way of using them.
    pub(crate) fn compile(definition: &'d Definition, goal: Goal) -> Result<Code, Refusal> {
        let mut equations: BTreeMap<SymbolId, Vec<&Rule>> = BTreeMap::new();
        let mut rewrites = Vec::new();
        for rule in &definition.rules {
            match (rule.kind, definition.store.view(rule.left)) {
                (RuleKind::Rewrite, _) => rewrites.push(rule),
                (RuleKind::Equation, View::App { symbol, .. }) => {
                    equations.entry(symbol).or_default().push(rule);
                }
                (RuleKind::Equation, _) => {
                    let message = "the left side of a function rule has to be a call".to_owned();
                    return Err(Refusal { origin: rule.origin.clone(), message });
                }
                // These are only for terms with unknowns.
                (RuleKind::Simplification, _) => {}
            }
        }
        let ways = choose_ways(definition, &equations);
        let tested =
            equations.iter().map(|(&symbol, rules)| (symbol, tested_sort(definition, rules)));
        let sort_tests = tested.filter_map(|(symbol, sort)| Some((symbol, sort?))).collect();
        let code = Code { ways, ..Code::default() };
        let mut compiler = Compiler { definition, sort_tests, code };
        for (symbol, rules) in equations {
            if let Way::Rules(_) = compiler.code.ways[symbol.0 as usize] {
                let function = compiler.function(symbol, rules)?;
                compiler.code.functions.push(function);
            }
        }
        compiler.code.step = compiler.steps(rewrites, goal)?;
        Ok(compiler.code)
    }

    fn function(&mut self, symbol: SymbolId, rules: Vec<&'d Rule>) -> Result<Function, Refusal> {
        let declared = self.definition.symbol(symbol);
        let count = number(declared.args.len());
        let none_fits = match declared.role {
            Role::Rewritten => Instruction::Keep { symbol, count },
            _ => Instruction::Undefined { symbol, count },
        };
        Tree::compile(self, rules, Goal::Function, &declared.args, none_fits)
    }

    fn steps(&mut self, rules: Vec<&'d Rule>, goal: Goal) -> Result<Function, Refusal> {
        let definition = self.definition;
        let sort_of = |rule: &Rule| definition.sort_of(&definition.store, rule.left);
        let sort = match definition.initializer {
            Some(initializer) => definition.symbol(initializer).result,
            None => rules.first().map_or(SortId(0), |rule| sort_of(rule)),
        };
        if let Some(rule) = rules.iter().find(|rule| sort_of(rule) != sort) {
            let message = "a rewrite rule has to be about the whole configuration".to_owned();
            return Err(Refusal { origin: rule.origin.clone(), message });
        }
        self.code.outline = match goal {
            Goal::Step => Outline::common(definition, &self.code.ways, &rules, sort),
            _ => Outline::any(sort),
        };
        let sorts = self.code.outline.sorts();
        Tree::compile(self, rules, goal, &sorts, Instruction::Finished)
    }

    /// The parts of one side of a rewrite rule that are inside the outline.
    pub(crate) fn parts(&self, side: TermId) -> Vec<TermId> {
        let parts = self.code.outline.take_apart(&self.definition.store, side);
        parts.expect("the outline was made from these rules")
    }

    /// The place of the next instruction.
    pub(crate) fn position(&self) -> Pc {
        number(self.code.instructions.len())
    }

    pub(crate) fn emit(&mut self, instruction: Instruction) -> Pc {
        let place = self.position();
        self.code.instructions.push(instruction);
        place
    }

    pub(crate) fn add_table(&mut self, table: Table) -> u32 {
        self.code.tables.push(table);
        number(self.code.tables.len() - 1)
    }

    /// Writes the instructions that put the value of a term on the stack.
    pub(crate) fn expression(
        &mut self,
        term: TermId,
        found: &[(TermId, Source)],
    ) -> Result<(), String> {
        let expression = Expression {
            definition: self.definition,
            ways: &self.code.ways,
            store: &self.definition.store,
            found: found.iter().cloned().collect(),
            finished: Finished::Constants,
        };
        expression.compile(term, &mut self.code.instructions).map(|_| ())
    }

    /// Turns the calls from `start` on that are the last thing a function does into tail calls, so
    /// that a loop written as a function needs no more room with each round.
    pub(crate) fn mark_tail_calls(&mut self, start: Pc) {
        for place in start as usize..self.code.instructions.len() {
            let Instruction::Call { function, count } = self.code.instructions[place] else {
                continue;
            };
            let mut next = place + 1;
            while let Instruction::Jump { to } = self.code.instructions[next] {
                next = to as usize;
            }
            if let Instruction::Return = self.code.instructions[next] {
                self.code.instructions[place] = Instruction::TailCall { function, count };
            }
        }
    }
}

/// Decides how each symbol is computed. A built-in operation comes before the rules that K gives
/// for it, because those are only another way to say the same.
fn choose_ways(definition: &Definition, equations: &BTreeMap<SymbolId, Vec<&Rule>>) -> Vec<Way> {
    let mut functions = 0..;
    let way = |(symbol, declared): (u32, &ferrule_kore::Symbol)| {
        let builtin = declared.hook.as_deref().and_then(ferrule_builtins::find);
        // Someone may have given its name to something else.
        let builtin = builtin.filter(|builtin| builtin.args == declared.args.len());
        match (declared.role, builtin) {
            (Role::Constructor | Role::Both, _) => Way::Build,
            (_, Some(builtin)) => Way::Builtin(builtin),
            _ if equations.contains_key(&SymbolId(symbol)) => {
                Way::Rules(functions.next().expect("there are enough numbers"))
            }
            _ => Way::Missing,
        }
    };
    (0..).zip(&definition.symbols).map(way).collect()
}

/// The symbols of the collection that a symbol belongs to, if it is one of them.
pub(crate) fn collection(definition: &Definition, symbol: SymbolId) -> Option<CollectionSymbols> {
    let symbols = definition.sort(definition.symbol(symbol).result).kind.collection()?;
    [symbols.unit, symbols.element, symbols.concat].contains(&symbol).then_some(symbols)
}

/// Everything that a collection is put together from, in order.
pub(crate) fn parts(store: &Store, term: TermId, symbols: CollectionSymbols) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut pending = vec![term];
    while let Some(term) = pending.pop() {
        match store.view(term) {
            View::App { symbol, args } if symbol == symbols.concat => {
                pending.extend(args.iter().rev());
            }
            View::App { symbol, .. } if symbol == symbols.unit => {}
            View::App { symbol, args } if symbol == symbols.element => {
                parts.push(Part::Element(args[0], args.get(1).copied()));
            }
            // A part without variables is a finished collection already.
            View::List { items, .. } => {
                parts.extend(items.iter().map(|&item| Part::Element(item, None)));
            }
            View::Set(set) => {
                parts.extend(store.items(set).into_iter().map(|item| Part::Element(item, None)));
            }
            View::Map(map) => {
                let entries = store.entries(map).into_iter();
                parts.extend(entries.map(|(key, value)| Part::Element(key, Some(value))));
            }
            _ => parts.push(Part::Collection(term)),
        }
    }
    parts
}

/// The variables in a term, each as often as it occurs.
pub(crate) fn variables(definition: &Definition, term: TermId) -> Vec<TermId> {
    let mut variables = Vec::new();
    let mut pending = vec![term];
    while let Some(term) = pending.pop() {
        match definition.store.view(term) {
            View::Unknown { .. } => variables.push(term),
            View::App { args, .. } => pending.extend(args),
            // Everything else is finished, so there is no variable in it.
            _ => {}
        }
    }
    variables
}

/// The name of a symbol, as its author knows it.
pub(crate) fn name(definition: &Definition, symbol: SymbolId) -> String {
    readable(&definition.symbol(symbol).name)
}

pub(crate) fn number(length: usize) -> u32 {
    u32::try_from(length).expect("a definition has fewer than 2^32 parts")
}
