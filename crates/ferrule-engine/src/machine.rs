//! Runs compiled rules.
//!
//! The machine has one stack. A call puts its arguments there, and they become the first registers
//! of the function. Its other registers follow, and above them the terms that it is working on.

use crate::code::{Code, Function, Instruction, Pc, Register};
use crate::engine::Engine;
use crate::run::{Limits, Run, Stop};
use crate::unknowns::{Partial, Pause, Unknowns};
use ferrule_builtins::{Call, Outcome, Problem};
use ferrule_term::{SortId, Store, SymbolId, TermId, View};
use std::time::Instant;

mod build;
mod calls;
mod decide;

use calls::{ROUND, next_cleanup};
use decide::Choice;

pub(crate) struct Machine<'a> {
    engine: &'a Engine,
    code: &'a Code,
    pub(crate) store: &'a mut Store,
    stack: Vec<TermId>,
    /// Where the registers of the current function start.
    base: usize,
    /// How many parts of the configuration the machine keeps.
    parts: usize,
    frames: Vec<Frame<'a>>,
    choices: Vec<Choice>,
    /// The entries that the choices still have to try, keys and values in turn, last one first.
    entries: Vec<TermId>,
    /// The configurations that a search has found from the current one.
    found: Vec<TermId>,
    /// The priority of the rules that found them.
    found_priority: u32,
    /// How many rewrite rules were applied, and how many may be.
    pub(crate) depth: u64,
    pub(crate) most_depth: u64,
    /// How many rules were applied, those of functions included.
    pub(crate) applied: u64,
    limits: Limits,
    deadline: Option<Instant>,
    pub(crate) interrupted: &'a mut dyn FnMut() -> bool,
    /// How to compute with unknown values, if that is wanted.
    unknowns: Option<&'a mut dyn Unknowns>,
    /// The first arguments of an "and" or an "or" that aren't known, while the second is computed.
    open: Vec<Open>,
    /// The limits are looked at when this many rules were applied.
    next_check: u64,
    /// The memory is cleaned up when the store has grown to this size.
    collect_at: usize,
    /// The store's empty tables from before the last cleanup.
    spare: Option<Store>,
    /// How many terms the store had at the start. The caller may still use those.
    kept: usize,
}

/// Where a function goes on when the one that it called is done.
struct Frame<'a> {
    code: &'a [Instruction],
    next: Pc,
    base: usize,
    choices: usize,
}

/// An "and" or an "or" whose first argument isn't known.
#[derive(Clone, Copy)]
struct Open {
    symbol: SymbolId,
    condition: TermId,
    /// Where on the stack it is.
    at: usize,
}

/// How a run ended by itself.
pub(crate) enum End {
    /// With the value of the term that it was given.
    Value(TermId),
    /// In a configuration that no rule fits, or at the depth that was asked for.
    Configuration { term: TermId, finished: bool },
    /// After trying every rule on one configuration.
    Found(Vec<TermId>),
}

impl<'a> Machine<'a> {
    pub(crate) fn new(
        engine: &'a Engine,
        code: &'a Code,
        store: &'a mut Store,
        limits: Limits,
        interrupted: &'a mut dyn FnMut() -> bool,
    ) -> Machine<'a> {
        Machine {
            engine,
            code,
            kept: store.len(),
            collect_at: next_cleanup(store, limits),
            store,
            stack: Vec::new(),
            base: 0,
            parts: 0,
            frames: Vec::new(),
            choices: Vec::new(),
            entries: Vec::new(),
            found: Vec::new(),
            found_priority: 0,
            depth: 0,
            most_depth: u64::MAX,
            applied: 0,
            limits,
            deadline: Instant::now().checked_add(limits.time),
            interrupted,
            unknowns: None,
            open: Vec::new(),
            next_check: ROUND.min(limits.steps.saturating_add(1)),
            spare: None,
        }
    }

    /// Computes with unknown values, instead of stopping at the first one.
    pub(crate) fn with_unknowns(mut self, unknowns: &'a mut dyn Unknowns) -> Machine<'a> {
        self.unknowns = Some(unknowns);
        self.keep_everything();
        self
    }

    /// Never throws a term away, for a caller that holds on to some between two steps.
    pub(crate) fn keep_everything(&mut self) {
        self.collect_at = usize::MAX;
    }

    /// Computes a term that was compiled to `code`, with its finished parts in `registers`.
    pub(crate) fn value(
        &mut self,
        code: &'a [Instruction],
        registers: Vec<TermId>,
    ) -> Result<TermId, Stop> {
        self.stack = registers;
        match self.execute(code, 0)? {
            End::Value(term) => Ok(term),
            _ => unreachable!("only the code for the rewrite rules ends in a configuration"),
        }
    }

    /// Goes on until no rule fits, or until `depth` rewrite rules were applied in all.
    pub(crate) fn go_to(&mut self, depth: u64, configuration: TermId) -> Result<Run, Stop> {
        self.most_depth = depth;
        match self.rewrite(configuration)? {
            End::Configuration { term, finished } => Ok(Run { term, steps: self.depth, finished }),
            _ => unreachable!("only a search ends in another way"),
        }
    }

    /// Applies rewrite rules to a configuration without functions, until none fits, `depth` of them
    /// were applied, or an unknown value has to be known.
    pub(crate) fn explore(mut self, configuration: TermId, depth: u64) -> Result<Partial, Stop> {
        self.most_depth = depth;
        let (term, pause) = match self.rewrite(configuration) {
            Ok(End::Configuration { term, finished: true }) => (term, Pause::Finished),
            Ok(End::Configuration { term, finished: false }) => (term, Pause::Depth),
            Ok(_) => unreachable!("only a search ends in another way"),
            Err(stop) => match self.reason(stop) {
                // The first step may have stopped before it has taken the configuration apart.
                Stop::Unknown(term) if self.depth == 0 => (configuration, Pause::Depends(term)),
                Stop::Unknown(term) => (self.before_step(), Pause::Depends(term)),
                stop => return Err(stop),
            },
        };
        Ok(Partial { term, steps: self.depth, applied: self.applied, pause })
    }

    /// Applies rewrite rules to a configuration.
    pub(crate) fn rewrite(&mut self, configuration: TermId) -> Result<End, Stop> {
        let Function { start, registers } = self.code.step;
        self.stack = match self.code.outline.take_apart(self.store, configuration) {
            Ok(parts) => parts,
            Err(part) if matches!(self.store.view(part), View::Unknown { .. }) => {
                return Err(Stop::Unknown(part));
            }
            // Every rule wants a configuration of another form.
            Err(_) => return Ok(End::Configuration { term: configuration, finished: true }),
        };
        self.parts = self.stack.len();
        self.stack.resize(registers as usize, TermId::FALSE);
        self.choices.clear();
        self.entries.clear();
        self.execute(&self.code.instructions, start)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one long match, with a few simple lines to each case"
    )]
    fn execute(&mut self, code: &'a [Instruction], start: Pc) -> Result<End, Stop> {
        let (mut code, mut pc) = (code, start);
        loop {
            let instruction = code[pc as usize];
            pc += 1;
            match instruction {
                Instruction::Symbol { term, table, to, otherwise } => {
                    pc = self.symbol(term, table, to)?.unwrap_or(otherwise);
                }
                Instruction::OneSymbol { term, symbol, to, then, otherwise } => {
                    pc = if self.one_symbol(term, symbol, to)? { then } else { otherwise };
                }
                Instruction::Value { term, table, otherwise } => {
                    pc = self.value_in(term, table)?.unwrap_or(otherwise);
                }
                Instruction::Same { a, b, then, otherwise } => {
                    pc = if self.same(a, b)? { then } else { otherwise };
                }
                Instruction::Sort { term, sort, then, otherwise } => {
                    pc = if self.has_sort(term, sort)? { then } else { otherwise };
                }
                Instruction::Items { list, shape, to, then, otherwise } => {
                    pc = if self.items(list, shape, to)? { then } else { otherwise };
                }
                Instruction::Lookup { map, key, to, then, otherwise } => {
                    pc = if self.lookup(map, key, to)? { then } else { otherwise };
                }
                Instruction::Size { map, size, then, otherwise } => {
                    pc = if self.has_size(map, size)? { then } else { otherwise };
                }
                Instruction::Choose { map, to, then, otherwise } => {
                    self.choose(map, Choice { entries: self.entries.len(), to, then, otherwise })?;
                    pc = self.next_choice();
                }
                Instruction::Next => pc = self.next_choice(),

                Instruction::Store { to } => {
                    let term = self.pop();
                    self.set(to, term);
                }
                Instruction::Copy { from } => self.stack.push(self.get(from)),
                Instruction::Constant { term } => self.stack.push(term),
                Instruction::Middle { list, shape } => {
                    let term = self.middle(list, shape)?;
                    self.stack.push(term);
                }
                Instruction::Build { symbol, count } => {
                    let term = self.build(symbol, count);
                    self.stack.push(term);
                }
                Instruction::List { sort, count, lists } => self.list(sort, count, lists)?,
                Instruction::Insert { fresh } => self.insert(fresh)?,
                Instruction::InsertItem => self.insert_item()?,
                Instruction::Remove => self.remove()?,
                Instruction::Builtin { builtin, symbol, count } => {
                    self.builtin(builtin, symbol, count)?;
                }

                Instruction::Call { function, count } => {
                    let base = self.stack.len() - count as usize;
                    let (base, choices) =
                        (std::mem::replace(&mut self.base, base), self.choices.len());
                    self.frames.push(Frame { code, next: pc, base, choices });
                    (code, pc) = self.enter(function)?;
                }
                Instruction::TailCall { function, count } => {
                    let args = self.stack.len() - count as usize;
                    self.stack.drain(self.base..args);
                    self.drop_choices(self.frames.last().map_or(0, |frame| frame.choices));
                    (code, pc) = self.enter(function)?;
                }
                Instruction::Return => match self.leave() {
                    Ok(frame) => (code, pc) = frame,
                    Err(term) => return Ok(End::Value(term)),
                },
                Instruction::Keep { symbol, count } => {
                    let term = self.build_call(symbol, count);
                    self.stack.push(term);
                    match self.leave() {
                        Ok(frame) => (code, pc) = frame,
                        Err(term) => return Ok(End::Value(term)),
                    }
                }
                Instruction::Undefined { symbol, count } => {
                    return Err(Stop::Undefined(self.build_call(symbol, count)));
                }
                Instruction::Unsupported { symbol } => return Err(Stop::Unsupported(symbol)),

                Instruction::JumpUnless { otherwise } => {
                    if !self.pop_bool()? {
                        pc = otherwise;
                    }
                }
                Instruction::JumpKeeping { symbol, value, to } => {
                    if self.first_decides(symbol, value)? {
                        pc = to;
                    }
                }
                Instruction::Both => self.both()?,
                Instruction::Jump { to } => pc = to,
                Instruction::Chosen => {
                    self.applied += 1;
                    if self.applied >= self.next_check {
                        self.check_limits()?;
                    }
                }

                Instruction::Step => {
                    self.start_step()?;
                    if self.depth == self.most_depth {
                        return Ok(self.configuration(false));
                    }
                    pc = self.code.step.start;
                }
                Instruction::Found { then } => {
                    self.found.extend(self.stack.pop());
                    pc = then;
                }
                Instruction::Priority { priority } => {
                    if !self.found.is_empty() && self.found_priority < priority {
                        return Ok(End::Found(std::mem::take(&mut self.found)));
                    }
                    self.found_priority = priority;
                }
                Instruction::Finished => {
                    let found = std::mem::take(&mut self.found);
                    if !found.is_empty() {
                        return Ok(End::Found(found));
                    }
                    return Ok(self.configuration(true));
                }
            }
        }
    }

    fn get(&self, register: Register) -> TermId {
        self.stack[self.base + register as usize]
    }

    fn set(&mut self, register: Register, term: TermId) {
        self.stack[self.base + register as usize] = term;
    }

    fn pop(&mut self) -> TermId {
        self.stack.pop().expect("the compiler puts an argument there first")
    }

    fn pop_bool(&mut self) -> Result<bool, Stop> {
        match self.pop() {
            TermId::TRUE => Ok(true),
            TermId::FALSE => Ok(false),
            unknown => self.decide(unknown).ok_or(Stop::Unknown(unknown)),
        }
    }

    fn decide(&mut self, condition: TermId) -> Option<bool> {
        self.unknowns.as_mut()?.decide(self.store, condition)
    }

    /// Whether the first argument of an "and" or an "or" is enough. If it isn't known, it stays on
    /// the stack.
    fn first_decides(&mut self, symbol: SymbolId, enough: bool) -> Result<bool, Stop> {
        let condition = self.pop();
        self.stack.push(condition);
        match self.pop_bool() {
            Ok(value) if value == enough => {
                self.stack.push(TermId::from_bool(value));
                Ok(true)
            }
            Ok(_) => Ok(false),
            Err(_) if self.unknowns.is_some() => {
                self.open.push(Open { symbol, condition, at: self.stack.len() });
                self.stack.push(condition);
                Ok(false)
            }
            Err(stop) => Err(stop),
        }
    }

    /// Puts the arguments of an "and" or an "or" together, if the first one is still there.
    fn both(&mut self) -> Result<(), Stop> {
        if let Some(open) = self.open.pop_if(|open| open.at + 2 == self.stack.len()) {
            let (sort, _) = self.engine.result(open.symbol);
            let hook = if self.engine.is_and(open.symbol) { "BOOL.and" } else { "BOOL.or" };
            let result = self.unknown_result(hook, 2, sort, 0);
            let result = result.map_err(|_| Stop::Unknown(open.condition))?;
            self.stack.truncate(open.at);
            self.stack.push(result);
        }
        Ok(())
    }

    /// Computes an operation on unknown values. Its arguments stay on the stack.
    fn unknown_result(
        &mut self,
        hook: &'static str,
        count: usize,
        sort: SortId,
        width: u32,
    ) -> Outcome {
        let Some(unknowns) = self.unknowns.as_mut() else { return Err(Problem::Unknown) };
        let args = &self.stack[self.stack.len() - count..];
        let names = self.engine.names();
        unknowns.apply(hook, &mut Call { store: self.store, args, sort, width, names })
    }

    /// The reason to stop. If the second argument of an "and" can't be computed, the first one has
    /// to be known before, because it may make the second one superfluous.
    pub(crate) fn reason(&mut self, stop: Stop) -> Stop {
        match (stop, self.open.pop()) {
            (Stop::Undefined(_) | Stop::Unknown(_), Some(open)) => Stop::Unknown(open.condition),
            _ => stop,
        }
    }

    /// The configuration that the last step started from, after that step has stopped.
    pub(crate) fn before_step(&mut self) -> TermId {
        self.code.outline.build(self.store, &self.stack[..self.parts])
    }
}
