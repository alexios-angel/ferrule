//! Compiles terms that are to be computed: right sides, side conditions and inputs.
//!
//! The instructions work on a stack, the parts of a term before the term itself. A term can be
//! very deep, so this uses a list of what is still to be written and no recursion.

use crate::code::{Instruction, Pc};
use crate::compile::{Part, Way, list_symbols, number, parts};
use crate::rows::Source;
use ferrule_kore::{CollectionSymbols, Definition};
use ferrule_term::{Store, TermId, View};
use std::collections::{HashMap, HashSet};

/// How finished parts get on the stack.
pub(crate) enum Finished {
    /// The term belongs to a rule. Its finished parts are constants, and its unknowns are variables.
    Constants,
    /// The term is an input. Its finished parts, unknowns included, are put into registers first.
    Registers(Vec<TermId>),
}

pub(crate) struct Expression<'a> {
    pub(crate) definition: &'a Definition,
    pub(crate) ways: &'a [Way],
    /// Where the term is.
    pub(crate) store: &'a Store,
    /// Which parts of the term are there already.
    pub(crate) found: HashMap<TermId, Source>,
    pub(crate) finished: Finished,
}

/// What is still to be written. A jump goes to a numbered label until all of them are known.
enum Work {
    Term(TermId),
    Emit(Instruction),
    Label(u32),
}

/// The most parts that one `List` instruction can put together.
const MOST_PARTS: usize = 64;

impl Expression<'_> {
    /// Writes the instructions that put the value of a term on the stack. Gives the finished parts
    /// that have to be in the first registers.
    pub(crate) fn compile(
        mut self,
        term: TermId,
        code: &mut Vec<Instruction>,
    ) -> Result<Vec<TermId>, String> {
        let open = self.open_parts(term);
        let start = code.len();
        let mut labels: Vec<Pc> = Vec::new();
        let mut work = vec![Work::Term(term)];
        while let Some(next) = work.pop() {
            match next {
                Work::Emit(instruction) => code.push(instruction),
                Work::Label(label) => labels[label as usize] = number(code.len()),
                Work::Term(term) if self.found.contains_key(&term) || open.contains(&term) => {
                    work.extend(self.open_term(term, &mut labels)?.into_iter().rev());
                }
                Work::Term(term) => code.push(self.finished_term(term)),
            }
        }
        for instruction in &mut code[start..] {
            if let Instruction::JumpUnless { otherwise: to }
            | Instruction::JumpKeeping { to, .. }
            | Instruction::Jump { to } = instruction
            {
                *to = labels[*to as usize];
            }
        }
        match self.finished {
            Finished::Constants => Ok(Vec::new()),
            Finished::Registers(registers) => Ok(registers),
        }
    }

    /// The parts of a term in which something is still to be computed.
    fn open_parts(&self, root: TermId) -> HashSet<TermId> {
        let mut seen = HashSet::from([root]);
        let mut terms = vec![root];
        let mut next = 0;
        while let Some(&term) = terms.get(next) {
            if let View::App { args, .. } = self.store.view(term) {
                terms.extend(args.iter().filter(|&&arg| seen.insert(arg)));
            }
            next += 1;
        }
        // A term has a larger number than its parts, so they come first.
        terms.sort_unstable();
        let mut open = HashSet::new();
        for term in terms {
            let is_open = match self.store.view(term) {
                View::App { symbol, args } => {
                    !matches!(self.ways[symbol.0 as usize], Way::Build)
                        || args.iter().any(|arg| open.contains(arg))
                }
                View::Unknown { .. } => matches!(self.finished, Finished::Constants),
                _ => false,
            };
            if is_open {
                open.insert(term);
            }
        }
        open
    }

    fn finished_term(&mut self, term: TermId) -> Instruction {
        match &mut self.finished {
            Finished::Constants => Instruction::Constant { term },
            Finished::Registers(registers) => {
                registers.push(term);
                Instruction::Copy { from: number(registers.len() - 1) }
            }
        }
    }

    /// What has to be written for a term, in order.
    fn open_term(&self, term: TermId, labels: &mut Vec<Pc>) -> Result<Vec<Work>, String> {
        if let Some(source) = self.found.get(&term) {
            return Ok(load(source));
        }
        let View::App { symbol, args } = self.store.view(term) else {
            return Err(self.missing_variable(term));
        };
        if let Some(symbols) = list_symbols(self.definition, symbol) {
            return Ok(self.list(&parts(self.store, term, symbols), symbols));
        }
        let count = number(args.len());
        let instruction = match self.ways[symbol.0 as usize] {
            Way::Build => Instruction::Build { symbol, count },
            Way::Rules(function) => Instruction::Call { function, count },
            Way::Missing => Instruction::Unsupported { symbol },
            Way::Builtin(builtin) => match builtin.hook {
                "BOOL.and" | "BOOL.andThen" => return Ok(decided_by_first(args, false, labels)),
                "BOOL.or" | "BOOL.orElse" => return Ok(decided_by_first(args, true, labels)),
                "KEQUAL.ite" => return Ok(choice(args, labels)),
                _ => Instruction::Builtin { builtin, symbol, count },
            },
        };
        let args = args.iter().map(|&arg| Work::Term(arg));
        Ok(args.chain([Work::Emit(instruction)]).collect())
    }

    fn missing_variable(&self, term: TermId) -> String {
        let name = match self.store.view(term) {
            View::Unknown { name, .. } => match self.store.view(name) {
                View::String(name) => name,
                _ => unreachable!("a name is a string"),
            },
            _ => unreachable!("every other term is finished"),
        };
        let name = name.strip_prefix("Var").unwrap_or(name);
        format!("the variable {name} isn't on the left side")
    }

    fn list(&self, parts: &[Part], symbols: CollectionSymbols) -> Vec<Work> {
        let sort = self.definition.symbol(symbols.unit).result;
        let mut work = Vec::new();
        let (mut count, mut lists) = (0, 0);
        for part in parts {
            if count as usize == MOST_PARTS {
                // What is there so far becomes the first part of the rest.
                work.push(Work::Emit(Instruction::List { sort, count, lists }));
                (count, lists) = (1, 1);
            }
            let (term, is_list) = match *part {
                Part::Item(item) => (item, false),
                Part::List(list) => (list, true),
            };
            work.push(Work::Term(term));
            count += 1;
            lists = lists << 1 | u64::from(is_list);
        }
        work.push(Work::Emit(Instruction::List { sort, count, lists }));
        work
    }
}

/// Puts a part of the left side on the stack.
fn load(source: &Source) -> Vec<Work> {
    vec![Work::Emit(match *source {
        Source::Register(from) => Instruction::Copy { from },
        Source::Middle(list, shape) => Instruction::Middle { list, shape },
    })]
}

fn new_label(labels: &mut Vec<Pc>) -> u32 {
    labels.push(0);
    number(labels.len() - 1)
}

/// "And" and "or" compute the second argument only if the first doesn't have the value `enough`.
fn decided_by_first(args: &[TermId], enough: bool, labels: &mut Vec<Pc>) -> Vec<Work> {
    let end = new_label(labels);
    vec![
        Work::Term(args[0]),
        Work::Emit(Instruction::JumpKeeping { value: enough, to: end }),
        Work::Term(args[1]),
        Work::Label(end),
    ]
}

/// `#if` computes only the branch that is taken.
fn choice(args: &[TermId], labels: &mut Vec<Pc>) -> Vec<Work> {
    let (otherwise, end) = (new_label(labels), new_label(labels));
    vec![
        Work::Term(args[0]),
        Work::Emit(Instruction::JumpUnless { otherwise }),
        Work::Term(args[1]),
        Work::Emit(Instruction::Jump { to: end }),
        Work::Label(otherwise),
        Work::Term(args[2]),
        Work::Label(end),
    ]
}
