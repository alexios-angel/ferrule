//! Compiles a definition: a decision tree for each function, and one for the rewrite rules.

use crate::code::{Code, Function, Instruction, Pc, Table};
use crate::outline::Outline;
use crate::parts::number;
use crate::ways::{self, Way};
use condition::{SortTests, tested_sort};
use expression::{Expression, Finished};
use ferrule_kore::{Definition, Origin, Role, Rule, RuleKind};
use ferrule_term::{SortId, Store, SymbolId, TermId, View};
use rows::Source;
use std::collections::{BTreeMap, HashMap};
use std::fmt::{self, Display, Formatter};
use tree::Tree;

mod condition;
mod expression;
mod learn;
mod rows;
mod tree;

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

/// How the tree is used.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Goal {
    /// The rules of a function: the first one that fits gives the result.
    Function,
    /// The rewrite rules: the first one that fits makes the step.
    Step,
    /// The rewrite rules: every one that fits makes a step, among those with the same priority.
    AllSteps,
}

/// The rules of each function.
type Equations<'d> = BTreeMap<SymbolId, Vec<&'d Rule>>;

/// The rules of the functions, and the rewrite rules.
fn sorted_rules(definition: &Definition) -> Result<(Equations<'_>, Vec<&Rule>), Refusal> {
    let mut equations = Equations::new();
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
    Ok((equations, rewrites))
}

pub(crate) struct Compiler<'d> {
    definition: &'d Definition,
    sort_tests: SortTests,
    code: Code,
}

impl<'d> Compiler<'d> {
    /// Compiles every function, and the rewrite rules for one way of using them.
    pub(crate) fn compile(definition: &'d Definition, goal: Goal) -> Result<Code, Refusal> {
        let (equations, rewrites) = sorted_rules(definition)?;
        let ways = ways::choose(definition, &equations);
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
    fn parts(&self, side: TermId) -> Vec<TermId> {
        let parts = self.code.outline.take_apart(&self.definition.store, side);
        parts.expect("the outline was made from these rules")
    }

    /// The place of the next instruction.
    fn position(&self) -> Pc {
        number(self.code.instructions.len())
    }

    fn emit(&mut self, instruction: Instruction) -> Pc {
        let place = self.position();
        self.code.instructions.push(instruction);
        place
    }

    fn add_table(&mut self, table: Table) -> u32 {
        self.code.tables.push(table);
        number(self.code.tables.len() - 1)
    }

    /// Writes the instructions that put the value of a term on the stack.
    fn expression(&mut self, term: TermId, found: &[(TermId, Source)]) -> Result<(), String> {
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
    fn mark_tail_calls(&mut self, start: Pc) {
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

/// Compiles an input. Its finished parts have to be in the first registers.
pub(crate) fn input(
    definition: &Definition,
    ways: &[Way],
    store: &Store,
    term: TermId,
) -> (Vec<Instruction>, Vec<TermId>) {
    let finished = Finished::Registers(Vec::new());
    let expression = Expression { definition, ways, store, found: HashMap::new(), finished };
    let mut code = Vec::new();
    let registers = expression.compile(term, &mut code);
    code.push(Instruction::Return);
    (code, registers.expect("an input has no variables that could be missing"))
}
