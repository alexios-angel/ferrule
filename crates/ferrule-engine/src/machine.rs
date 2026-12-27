//! Runs compiled rules.
//!
//! The machine has one stack. A call puts its arguments there, and they become the first registers
//! of the function. Its other registers follow, and above them the terms that it is working on.

use crate::code::{Code, Function, Instruction, Pc, Register, Shape, Table};
use crate::engine::{Engine, Limit, Limits, Stop};
use ferrule_builtins::{Builtin, Call, Problem};
use ferrule_term::{SortId, Store, SymbolId, TermId, View};
use std::time::Instant;

/// The memory is not cleaned up before a run uses this many bytes.
const LEAST_GARBAGE: usize = 8 << 20;
/// After this many rules, the time is looked at again.
const ROUND: u64 = 1 << 12;

pub(crate) struct Machine<'a> {
    engine: &'a Engine,
    code: &'a Code,
    pub(crate) store: &'a mut Store,
    stack: Vec<TermId>,
    /// Where the registers of the current function start.
    base: usize,
    frames: Vec<Frame<'a>>,
    /// How many rules were applied.
    pub(crate) applied: u64,
    limits: Limits,
    deadline: Option<Instant>,
    interrupted: &'a mut dyn FnMut() -> bool,
    /// The limits are looked at when this many rules were applied.
    next_check: u64,
    /// The memory is cleaned up when the store has grown to this size.
    collect_at: usize,
}

/// Where a function goes on when the one that it called is done.
struct Frame<'a> {
    code: &'a [Instruction],
    next: Pc,
    base: usize,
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
            store,
            stack: Vec::new(),
            base: 0,
            frames: Vec::new(),
            applied: 0,
            limits,
            deadline: Instant::now().checked_add(limits.time),
            interrupted,
            next_check: ROUND.min(limits.steps.saturating_add(1)),
            collect_at: LEAST_GARBAGE.min(limits.memory / 2),
        }
    }

    /// Computes a term that was compiled to `code`, with its finished parts in `registers`.
    pub(crate) fn value(
        &mut self,
        code: &'a [Instruction],
        registers: Vec<TermId>,
    ) -> Result<TermId, Stop> {
        self.stack = registers;
        self.execute(code, 0)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one long match, with a few simple lines to each case"
    )]
    fn execute(&mut self, code: &'a [Instruction], start: Pc) -> Result<TermId, Stop> {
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
                Instruction::Builtin { builtin, symbol, count } => {
                    self.builtin(builtin, symbol, count)?;
                }

                Instruction::Call { function, count } => {
                    let base = self.stack.len() - count as usize;
                    let base = std::mem::replace(&mut self.base, base);
                    self.frames.push(Frame { code, next: pc, base });
                    (code, pc) = self.enter(function)?;
                }
                Instruction::TailCall { function, count } => {
                    let args = self.stack.len() - count as usize;
                    self.stack.drain(self.base..args);
                    (code, pc) = self.enter(function)?;
                }
                Instruction::Return => match self.leave() {
                    Ok(frame) => (code, pc) = frame,
                    Err(term) => return Ok(term),
                },
                Instruction::Keep { symbol, count } => {
                    let term = self.build_call(symbol, count);
                    self.stack.push(term);
                    match self.leave() {
                        Ok(frame) => (code, pc) = frame,
                        Err(term) => return Ok(term),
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
                Instruction::JumpKeeping { value, to } => {
                    if self.pop_bool()? == value {
                        self.stack.push(TermId::from_bool(value));
                        pc = to;
                    }
                }
                Instruction::Jump { to } => pc = to,
                Instruction::Chosen => {
                    self.applied += 1;
                    if self.applied >= self.next_check {
                        self.check_limits()?;
                    }
                }
            }
        }
    }

    fn get(&self, register: Register) -> TermId {
        self.stack[self.base + register as usize]
    }

    fn pop(&mut self) -> TermId {
        self.stack.pop().expect("the compiler puts an argument there first")
    }

    fn pop_bool(&mut self) -> Result<bool, Stop> {
        match self.pop() {
            TermId::TRUE => Ok(true),
            TermId::FALSE => Ok(false),
            unknown => Err(Stop::Unknown(unknown)),
        }
    }
}

/// Decisions.
impl Machine<'_> {
    /// Copies some terms into registers.
    fn set_all(&mut self, to: Register, terms: impl Fn(&Store) -> &[TermId]) {
        let start = self.base + to as usize;
        let terms = terms(self.store);
        self.stack[start..][..terms.len()].copy_from_slice(terms);
    }

    /// Stops if a term isn't known, because then nothing can be said about its form.
    fn known(&self, register: Register) -> Result<View<'_>, Stop> {
        let term = self.get(register);
        match self.store.view(term) {
            View::Unknown { .. } => Err(Stop::Unknown(term)),
            view => Ok(view),
        }
    }

    fn symbol(&mut self, term: Register, table: u32, to: Register) -> Result<Option<Pc>, Stop> {
        let View::App { symbol, .. } = self.known(term)? else { return Ok(None) };
        let Table::Symbols(first, places) = &self.code.tables[table as usize] else {
            unreachable!("the compiler made a table of symbols")
        };
        let place = symbol.0.checked_sub(*first).and_then(|at| places.get(at as usize));
        let Some(&place) = place.filter(|&&place| place != 0) else { return Ok(None) };
        self.arguments(term, to);
        Ok(Some(place))
    }

    fn one_symbol(&mut self, term: Register, wanted: SymbolId, to: Register) -> Result<bool, Stop> {
        let found = matches!(self.known(term)?, View::App { symbol, .. } if symbol == wanted);
        if found {
            self.arguments(term, to);
        }
        Ok(found)
    }

    fn arguments(&mut self, term: Register, to: Register) {
        let term = self.get(term);
        self.set_all(to, |store| match store.view(term) {
            View::App { args, .. } => args,
            _ => unreachable!("the caller has checked it"),
        });
    }

    fn value_in(&self, term: Register, table: u32) -> Result<Option<Pc>, Stop> {
        let term = self.get(term);
        let Table::Values(places) = &self.code.tables[table as usize] else {
            unreachable!("the compiler made a table of values")
        };
        match places.binary_search_by_key(&term, |&(value, _)| value) {
            Ok(at) => Ok(Some(places[at].1)),
            Err(_) if self.store.has_unknowns(term) => Err(Stop::Unknown(term)),
            Err(_) => Ok(None),
        }
    }

    fn same(&self, a: Register, b: Register) -> Result<bool, Stop> {
        let (a, b) = (self.get(a), self.get(b));
        if a != b
            && let Some(unknown) = [a, b].into_iter().find(|&term| self.store.has_unknowns(term))
        {
            return Err(Stop::Unknown(unknown));
        }
        Ok(a == b)
    }

    fn has_sort(&self, term: Register, wanted: SortId) -> Result<bool, Stop> {
        let term = self.get(term);
        let definition = self.engine.definition();
        let sort = definition.sort_of(self.store, term);
        if definition.is_subsort(sort, wanted) {
            return Ok(true);
        }
        // An unknown of a larger sort may turn out to be of the smaller one.
        if matches!(self.store.view(term), View::Unknown { .. })
            && definition.is_subsort(wanted, sort)
        {
            return Err(Stop::Unknown(term));
        }
        Ok(false)
    }

    fn items(&mut self, list: Register, shape: Shape, to: Register) -> Result<bool, Stop> {
        let View::List { items, .. } = self.known(list)? else { return Ok(false) };
        let (length, front, back) = (items.len(), shape.front as usize, shape.back as usize);
        if length < front + back || (shape.exact && length != front + back) {
            return Ok(false);
        }
        let list = self.get(list);
        self.set_all(to, |store| &list_items(store, list)[..front]);
        self.set_all(to + u32::from(shape.front), |store| {
            &list_items(store, list)[length - back..]
        });
        Ok(true)
    }
}

fn list_items(store: &Store, list: TermId) -> &[TermId] {
    match store.view(list) {
        View::List { items, .. } => items,
        _ => unreachable!("the caller has checked it"),
    }
}

/// Building terms.
impl Machine<'_> {
    /// Builds a term from the arguments on the stack, and takes them away.
    fn build(&mut self, symbol: SymbolId, count: u32) -> TermId {
        let args = self.stack.len() - count as usize;
        let term = self.store.app(symbol, &self.stack[args..]);
        self.stack.truncate(args);
        term
    }

    /// The items of a list that a pattern didn't take.
    fn middle(&mut self, list: Register, shape: Shape) -> Result<TermId, Stop> {
        let View::List { sort, items } = self.known(list)? else {
            unreachable!("`Items` has checked that this is a list")
        };
        let items = items[shape.front as usize..items.len() - shape.back as usize].to_vec();
        Ok(self.store.list(sort, &items))
    }

    fn list(&mut self, sort: SortId, count: u32, lists: u64) -> Result<(), Stop> {
        let start = self.stack.len() - count as usize;
        let mut items = Vec::with_capacity(count as usize);
        for (place, &part) in self.stack[start..].iter().enumerate() {
            if lists >> (count as usize - 1 - place) & 1 == 0 {
                items.push(part);
                continue;
            }
            match self.store.view(part) {
                View::List { items: more, .. } => items.extend_from_slice(more),
                _ => return Err(Stop::Unknown(part)),
            }
        }
        self.stack.truncate(start);
        let list = self.store.list(sort, &items);
        self.stack.push(list);
        Ok(())
    }

    /// Builds the current call again. Its arguments are still in the first registers.
    fn build_call(&mut self, symbol: SymbolId, count: u32) -> TermId {
        self.stack.truncate(self.base + count as usize);
        self.build(symbol, count)
    }

    fn builtin(
        &mut self,
        builtin: &'static Builtin,
        symbol: SymbolId,
        count: u32,
    ) -> Result<(), Stop> {
        let args = self.stack.len() - count as usize;
        let (sort, width) = self.engine.result(symbol);
        let mut call = Call {
            store: self.store,
            args: &self.stack[args..],
            sort,
            width,
            names: self.engine.names(),
        };
        let result = match (builtin.run)(&mut call) {
            Ok(result) => result,
            Err(Problem::TooLarge) => return Err(Stop::Limit(Limit::Memory)),
            Err(problem) => {
                let term = self.build(symbol, count);
                return Err(match problem {
                    Problem::Undefined => Stop::Undefined(term),
                    _ => Stop::Unknown(term),
                });
            }
        };
        self.stack.truncate(args);
        self.stack.push(result);
        Ok(())
    }
}

/// Calls and limits.
impl<'a> Machine<'a> {
    /// Starts a function whose arguments are on the stack.
    fn enter(&mut self, function: u32) -> Result<(&'a [Instruction], Pc), Stop> {
        let Function { start, registers } = self.code.functions[function as usize];
        self.stack.resize(self.base + registers as usize, TermId::FALSE);
        self.collect()?;
        Ok((&self.code.instructions, start))
    }

    /// Ends the current function. Gives the place to go on at, or the result if there is none.
    fn leave(&mut self) -> Result<(&'a [Instruction], Pc), TermId> {
        let result = self.pop();
        let Some(Frame { code, next, base }) = self.frames.pop() else {
            return Err(result);
        };
        self.stack.truncate(self.base);
        self.stack.push(result);
        self.base = base;
        Ok((code, next))
    }

    /// Throws away the terms that nothing needs any more, once there are enough of them.
    fn collect(&mut self) -> Result<(), Stop> {
        if self.store.bytes_used() < self.collect_at {
            return Ok(());
        }
        self.store.collect(&mut self.stack);
        // While it is cleaned up, there are two copies of what is needed. So a store may only fill
        // half of the memory, and it has to have some room left afterwards.
        let (most, used) = (self.limits.memory / 2, self.store.bytes_used());
        self.collect_at = LEAST_GARBAGE.max(4 * used).min(most);
        if used > most / 4 * 3 { Err(Stop::Limit(Limit::Memory)) } else { Ok(()) }
    }

    fn check_limits(&mut self) -> Result<(), Stop> {
        let own = self.stack.len() * size_of::<TermId>() + self.frames.len() * size_of::<Frame>();
        if self.store.bytes_used() + own > self.limits.memory {
            return Err(Stop::Limit(Limit::Memory));
        }
        if self.applied > self.limits.steps {
            return Err(Stop::Limit(Limit::Steps));
        }
        self.next_check = (self.applied + ROUND).min(self.limits.steps.saturating_add(1));
        if self.deadline.is_some_and(|deadline| Instant::now() > deadline) {
            return Err(Stop::Limit(Limit::Time));
        }
        if (self.interrupted)() { Err(Stop::Interrupted) } else { Ok(()) }
    }
}
