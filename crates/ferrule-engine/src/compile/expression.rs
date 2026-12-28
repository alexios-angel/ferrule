//! Compiles terms that are to be computed: right sides, side conditions and inputs.
//!
//! The instructions work on a stack, the parts of a term before the term itself. A term can be
//! very deep, so this uses a list of what is still to be written and no recursion.

use super::rows::Source;
use crate::code::{Instruction, Pc, Register};
use crate::parts::{Part, collection, number, parts};
use crate::ways::Way;
use ferrule_kore::{CollectionSymbols, Definition, Role, SortKind};
use ferrule_term::{Store, SymbolId, TermId, View};
use std::collections::{HashMap, HashSet};

/// How finished parts get on the stack.
pub(super) enum Finished {
    /// The term belongs to a rule. Its finished parts are constants, and its unknowns are variables.
    Constants,
    /// The term is an input. Its finished parts, unknowns included, are put into registers first.
    Registers(Vec<TermId>),
}

pub(super) struct Expression<'a> {
    pub(super) definition: &'a Definition,
    pub(super) ways: &'a [Way],
    /// Where the term is.
    pub(super) store: &'a Store,
    /// Which parts of the term are there already.
    pub(super) found: HashMap<TermId, Source>,
    pub(super) finished: Finished,
}

/// What is still to be written. A jump goes to a numbered label until all of them are known.
enum Work {
    Term(TermId),
    Emit(Instruction),
    Label(u32),
}

/// A map or a set that a pattern has taken entries out of.
#[derive(Clone, Copy)]
struct Old<'f> {
    /// The variable for what the pattern left.
    rest: TermId,
    map: Register,
    /// The keys of the entries that it took.
    taken: &'f [Register],
}

/// The most parts that one `List` instruction can put together.
const MOST_PARTS: usize = 64;

impl Expression<'_> {
    /// Writes the instructions that put the value of a term on the stack. Gives the finished parts
    /// that have to be in the first registers.
    pub(super) fn compile(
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
            terms.extend(self.store.parts(term).into_iter().filter(|&part| seen.insert(part)));
            next += 1;
        }
        // A term has a larger number than its parts, so they come first.
        terms.sort_unstable();
        let mut open = HashSet::new();
        for term in terms {
            let is_open = match self.store.view(term) {
                View::App { symbol, .. } => !matches!(self.ways[symbol.0 as usize], Way::Build),
                View::Unknown { .. } => matches!(self.finished, Finished::Constants),
                _ => false,
            };
            if is_open || self.store.parts(term).iter().any(|part| open.contains(part)) {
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
        let (symbol, args) = match self.store.view(term) {
            View::App { symbol, args } => (symbol, args),
            View::Unknown { name, .. } => return Err(self.missing_variable(name)),
            // Only a collection can have open parts in another way.
            _ => {
                let sort = self.definition.sort_of(self.store, term);
                let symbols = self.definition.sort(sort).kind.collection();
                let symbols = symbols.expect("every other value is finished");
                return Ok(self.collection(term, symbols));
            }
        };
        if let Some(symbols) = collection(self.definition, symbol) {
            return Ok(self.collection(term, symbols));
        }
        if self.definition.symbol(symbol).role == Role::Both {
            // This is a key to be looked up. Whatever is found is compared with both sides.
            return Ok(vec![Work::Term(args[0])]);
        }
        let count = number(args.len());
        let instruction = match self.ways[symbol.0 as usize] {
            Way::Build => Instruction::Build { symbol, count },
            Way::Rules(function) => Instruction::Call { function, count },
            Way::Missing => Instruction::Unsupported { symbol },
            Way::Builtin(builtin) => match builtin.hook {
                "BOOL.and" | "BOOL.andThen" => {
                    return Ok(decided_by_first(symbol, args, false, labels));
                }
                "BOOL.or" | "BOOL.orElse" => {
                    return Ok(decided_by_first(symbol, args, true, labels));
                }
                "KEQUAL.ite" => return Ok(choice(args, labels)),
                _ => Instruction::Builtin { builtin, symbol, count },
            },
        };
        let args = args.iter().map(|&arg| Work::Term(arg));
        Ok(args.chain([Work::Emit(instruction)]).collect())
    }

    fn missing_variable(&self, name: TermId) -> String {
        let View::String(name) = self.store.view(name) else { unreachable!("a name is a string") };
        let name = name.strip_prefix("Var").unwrap_or(name);
        format!("the variable {name} isn't on the left side")
    }

    fn collection(&self, term: TermId, symbols: CollectionSymbols) -> Vec<Work> {
        let sort = self.definition.symbol(symbols.unit).result;
        let parts = parts(self.store, term, symbols);
        if let SortKind::List(_) = self.definition.sort(sort).kind {
            return self.list(&parts, symbols);
        }
        let old = self.old_collection(&parts);
        let taken = old.map_or(&[][..], |old| old.taken);
        let mut put_back = HashSet::new();
        let mut work = match old {
            Some(old) => self.keep_old(&parts, old),
            None => vec![self.builtin(symbols.unit, 0)],
        };
        for part in parts {
            match part {
                Part::Element(key, Some(value)) => {
                    // Only one entry can take the place of an old one. A second one with the same
                    // key is a mistake.
                    let fresh = self.taken_key(key, taken).is_none_or(|key| !put_back.insert(key));
                    work.extend([Work::Term(key), Work::Term(value)]);
                    work.push(Work::Emit(Instruction::Insert { fresh }));
                }
                Part::Element(item, None) if self.taken_key(item, taken).is_some() => {}
                Part::Element(item, None) => {
                    work.extend([Work::Term(item), Work::Emit(Instruction::InsertItem)]);
                }
                Part::Collection(term) if old.is_some_and(|old| old.rest == term) => {}
                Part::Collection(term) => {
                    work.extend([Work::Term(term), self.builtin(symbols.concat, 2)]);
                }
            }
        }
        work
    }

    /// The first part that is what a pattern has left of a map or a set.
    fn old_collection(&self, parts: &[Part]) -> Option<Old<'_>> {
        parts.iter().find_map(|part| match part {
            Part::Collection(rest) => match self.found.get(rest) {
                Some(Source::Without(map, taken)) => Some(Old { rest: *rest, map: *map, taken }),
                _ => None,
            },
            Part::Element(..) => None,
        })
    }

    /// Starts from the old map or set, because changing it takes less work than building a new one.
    /// An entry that was taken out of it and is put back needs no removal.
    fn keep_old(&self, parts: &[Part], old: Old) -> Vec<Work> {
        let put_back = parts.iter().filter_map(|part| match part {
            Part::Element(key, _) => self.taken_key(*key, old.taken),
            Part::Collection(_) => None,
        });
        let put_back: Vec<Register> = put_back.collect();
        let mut work = vec![Work::Emit(Instruction::Copy { from: old.map })];
        for &key in old.taken.iter().filter(|key| !put_back.contains(key)) {
            work.push(Work::Emit(Instruction::Copy { from: key }));
            work.push(Work::Emit(Instruction::Remove));
        }
        work
    }

    /// The register of a key, if its entry is one of those that were taken out.
    fn taken_key(&self, key: TermId, taken: &[Register]) -> Option<Register> {
        match self.found.get(&key) {
            Some(Source::Register(register)) => taken.iter().find(|key| *key == register).copied(),
            _ => None,
        }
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
                Part::Element(item, _) => (item, false),
                Part::Collection(list) => (list, true),
            };
            work.push(Work::Term(term));
            count += 1;
            lists = lists << 1 | u64::from(is_list);
        }
        work.push(Work::Emit(Instruction::List { sort, count, lists }));
        work
    }

    /// The call of a symbol that is known to be built in.
    fn builtin(&self, symbol: SymbolId, count: u32) -> Work {
        match self.ways[symbol.0 as usize] {
            Way::Builtin(builtin) => Work::Emit(Instruction::Builtin { builtin, symbol, count }),
            _ => Work::Emit(Instruction::Unsupported { symbol }),
        }
    }
}

/// Puts a part of the left side on the stack.
fn load(source: &Source) -> Vec<Work> {
    match source {
        &Source::Register(from) => vec![Work::Emit(Instruction::Copy { from })],
        &Source::Middle(list, shape) => vec![Work::Emit(Instruction::Middle { list, shape })],
        Source::Without(map, taken) => {
            let removals = taken.iter().flat_map(|&key| {
                [Work::Emit(Instruction::Copy { from: key }), Work::Emit(Instruction::Remove)]
            });
            [Work::Emit(Instruction::Copy { from: *map })].into_iter().chain(removals).collect()
        }
    }
}

fn new_label(labels: &mut Vec<Pc>) -> u32 {
    labels.push(0);
    number(labels.len() - 1)
}

/// "And" and "or" compute the second argument only if the first doesn't have the value `enough`.
fn decided_by_first(
    symbol: SymbolId,
    args: &[TermId],
    enough: bool,
    labels: &mut Vec<Pc>,
) -> Vec<Work> {
    let end = new_label(labels);
    vec![
        Work::Term(args[0]),
        Work::Emit(Instruction::JumpKeeping { symbol, value: enough, to: end }),
        Work::Term(args[1]),
        Work::Emit(Instruction::Both),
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
