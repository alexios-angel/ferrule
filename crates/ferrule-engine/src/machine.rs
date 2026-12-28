//! Runs compiled rules.
//!
//! The machine has one stack. A call puts its arguments there, and they become the first registers
//! of the function. Its other registers follow, and above them the terms that it is working on.

use crate::code::{Code, Function, Instruction, Pc, Register, Shape, Table};
use crate::engine::{Engine, Limit, Limits, Run, Stop};
use crate::replay::Left;
use crate::unknowns::Unknowns;
use ferrule_builtins::{Builtin, Call, Outcome, Problem};
use ferrule_term::{Collection, SortId, Store, SymbolId, TermId, View};
use std::time::Instant;

/// The memory is not cleaned up before a run uses this many bytes.
const LEAST_GARBAGE: usize = 1 << 20;
/// After this many rules, the time is looked at again.
const ROUND: u64 = 1 << 12;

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

/// A place where another entry of a map or a set can be tried.
struct Choice {
    /// Where its entries start.
    entries: usize,
    to: Register,
    then: Pc,
    otherwise: Pc,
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

/// The size at which a store is cleaned up. That copies whatever is still needed, the terms of the
/// caller included, so the store has to grow to a multiple of its size first.
fn next_cleanup(store: &Store, limits: Limits) -> usize {
    LEAST_GARBAGE.max(4 * store.bytes_used()).min(limits.memory / 2)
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

/// Decisions.
impl Machine<'_> {
    /// Copies some terms into registers.
    fn set_all(&mut self, to: Register, terms: impl Fn(&Store) -> &[TermId]) {
        let start = self.base + to as usize;
        let terms = terms(self.store);
        self.stack[start..][..terms.len()].copy_from_slice(terms);
    }

    /// Stops if a term isn't known, because then nothing can be said about its form. An unknown
    /// integer has no parts either, so it is no reason to stop.
    fn known(&self, register: Register) -> Result<View<'_>, Stop> {
        let term = self.get(register);
        match self.store.view(term) {
            View::Unknown { sort, .. } if !self.engine.definition().sort(sort).kind.is_value() => {
                Err(Stop::Unknown(term))
            }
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

    fn value_in(&mut self, term: Register, table: u32) -> Result<Option<Pc>, Stop> {
        let term = self.get(term);
        let term = self.decide(term).map_or(term, TermId::from_bool);
        let Table::Values(places) = &self.code.tables[table as usize] else {
            unreachable!("the compiler made a table of values")
        };
        match places.binary_search_by_key(&term, |&(value, _)| value) {
            Ok(at) => Ok(Some(places[at].1)),
            Err(_) => {
                let maybe = places.iter().any(|&(value, _)| self.store.may_be_equal(term, value));
                if maybe { Err(Stop::Unknown(term)) } else { Ok(None) }
            }
        }
    }

    fn same(&self, a: Register, b: Register) -> Result<bool, Stop> {
        let (a, b) = (self.get(a), self.get(b));
        if a != b && self.store.may_be_equal(a, b) {
            let unknown = if self.store.has_unknowns(a) { a } else { b };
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
        // An unknown may turn out to be of any sort below its own.
        if matches!(self.store.view(term), View::Unknown { .. })
            && definition.have_common_subsort(wanted, sort)
        {
            return Err(Stop::Unknown(term));
        }
        Ok(false)
    }

    /// An operation on a map or a list of which something isn't known. If that can't be computed, the
    /// run stops because of the term `unknown`.
    fn part(
        &mut self,
        hook: &'static str,
        args: &[TermId],
        unknown: TermId,
    ) -> Result<TermId, Stop> {
        let Some(unknowns) = self.unknowns.as_mut() else { return Err(Stop::Unknown(unknown)) };
        let sort = self.engine.definition().sort_of(self.store, args[0]);
        let names = self.engine.names();
        let mut call = Call { store: self.store, args, sort, width: 0, names };
        unknowns.part(hook, &mut call).map_err(|_| Stop::Unknown(unknown))
    }

    /// Whether a map or a list, of which something isn't known, has this size. If `hook` says so, it
    /// may also be larger.
    fn compare_size(
        &mut self,
        [size, compare]: [&'static str; 2],
        term: TermId,
        wanted: usize,
    ) -> Result<bool, Stop> {
        let size = self.part(size, &[term], term)?;
        let wanted = i64::try_from(wanted).expect("a pattern is short");
        let wanted = self.store.small_int(wanted);
        Ok(self.part(compare, &[size, wanted], term)? == TermId::TRUE)
    }

    /// Whether this is an unknown list, set or map.
    fn is_unknown(&self, term: TermId) -> bool {
        matches!(self.store.view(term), View::Unknown { .. })
    }

    /// Like `items`, for a list that isn't known.
    fn unknown_items(&mut self, list: TermId, shape: Shape, to: Register) -> Result<bool, Stop> {
        let (front, back) = (i64::from(shape.front), i64::from(shape.back));
        let compare = if shape.exact { "INT.eq" } else { "INT.ge" };
        let wanted = shape.front as usize + shape.back as usize;
        if !self.compare_size(["LIST.size", compare], list, wanted)? {
            return Ok(false);
        }
        for (place, to) in (0..front).chain(-back..0).zip(to..) {
            let place = self.store.small_int(place);
            let item = self.part("LIST.get", &[list, place], list)?;
            self.set(to, item);
        }
        Ok(true)
    }

    fn items(&mut self, list: Register, shape: Shape, to: Register) -> Result<bool, Stop> {
        if self.is_unknown(self.get(list)) {
            return self.unknown_items(self.get(list), shape, to);
        }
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

    /// The map or the set in a register, or nothing if something else is there.
    fn collection(&self, register: Register) -> Result<Option<Collection>, Stop> {
        Ok(match self.known(register)? {
            View::Set(collection) | View::Map(collection) => Some(collection),
            _ => None,
        })
    }

    fn has_size(&mut self, map: Register, size: u32) -> Result<bool, Stop> {
        if self.is_unknown(self.get(map)) {
            return self.compare_size(["MAP.size", "INT.eq"], self.get(map), size as usize);
        }
        let Some(collection) = self.collection(map)? else { return Ok(false) };
        // Two unknown items may turn out to be the same one, so a set can still get smaller. The
        // keys of a map are known to be different.
        let map = self.get(map);
        if matches!(self.store.view(map), View::Set(_))
            && (1..=collection.size).contains(&size)
            && collection.size > 1
            && self.store.has_unknown_keys(collection)
        {
            return Err(Stop::Unknown(map));
        }
        Ok(collection.size == size)
    }

    /// Like `lookup`, for a map or a key that isn't known.
    fn unknown_lookup(
        &mut self,
        [map, key]: [TermId; 2],
        to: Register,
        unknown: TermId,
    ) -> Result<bool, Stop> {
        let found = self.part("MAP.in_keys", &[key, map], unknown)? == TermId::TRUE;
        if found {
            let value = self.part("MAP.lookup", &[map, key], unknown)?;
            self.set(to, value);
        }
        Ok(found)
    }

    fn lookup(&mut self, map: Register, key: Register, to: Register) -> Result<bool, Stop> {
        if self.is_unknown(self.get(map)) {
            let (map, key) = (self.get(map), self.get(key));
            let unknown = if self.store.has_unknowns(key) { key } else { map };
            return self.unknown_lookup([map, key], to, unknown);
        }
        let Some(collection) = self.collection(map)? else { return Ok(false) };
        let key = self.get(key);
        let Some(value) = self.store.get(collection, key) else {
            // An unknown key could be any other, so "it isn't there" would be a guess.
            if collection.size > 0 && self.store.has_unknowns(key) {
                return self.unknown_lookup([self.get(map), key], to, key);
            }
            if self.store.has_unknown_keys(collection) {
                return self.unknown_lookup([self.get(map), key], to, self.get(map));
            }
            return Ok(false);
        };
        self.set(to, value);
        Ok(true)
    }

    /// Remembers every entry of a map or a set, to be tried one after the other.
    fn choose(&mut self, map: Register, choice: Choice) -> Result<(), Stop> {
        if let Some(collection) = self.collection(map)? {
            let entries = self.store.entries(collection).into_iter().rev();
            self.entries.extend(entries.flat_map(|(key, value)| [value, key]));
        }
        self.choices.push(choice);
        Ok(())
    }

    /// Puts the next entry of the last choice into its registers.
    fn next_choice(&mut self) -> Pc {
        let choice = self.choices.last().expect("the compiler puts a choice there first");
        let (to, then) = (choice.to, choice.then);
        if self.entries.len() == choice.entries {
            let otherwise = choice.otherwise;
            self.choices.pop();
            return otherwise;
        }
        let key = self.entries.pop().expect("there is an entry left");
        let value = self.entries.pop().expect("a key has a value");
        self.set(to, key);
        self.set(to + 1, value);
        then
    }

    fn drop_choices(&mut self, height: usize) {
        if let Some(first) = self.choices.get(height) {
            self.entries.truncate(first.entries);
            self.choices.truncate(height);
        }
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
        let term = self.get(list);
        if self.is_unknown(term) {
            let ends = [shape.front, shape.back].map(|end| self.store.small_int(end.into()));
            return self.part("LIST.range", &[term, ends[0], ends[1]], term);
        }
        let View::List { sort, items } = self.known(list)? else {
            unreachable!("`Items` has checked that this is a list")
        };
        let items = items[shape.front as usize..items.len() - shape.back as usize].to_vec();
        Ok(self.store.list(sort, &items))
    }

    fn list(&mut self, sort: SortId, count: u32, lists: u64) -> Result<(), Stop> {
        let start = self.stack.len() - count as usize;
        let is_list = |place: usize| lists >> (count as usize - 1 - place) & 1 != 0;
        let unknown = |(place, &part): (usize, &TermId)| is_list(place) && self.is_unknown(part);
        if self.stack[start..].iter().enumerate().any(unknown) {
            return self.join(sort, start, is_list);
        }
        let mut items = Vec::with_capacity(count as usize);
        for (place, &part) in self.stack[start..].iter().enumerate() {
            if !is_list(place) {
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

    /// Puts the parts of a list together, some of which aren't known.
    fn join(
        &mut self,
        sort: SortId,
        start: usize,
        is_list: impl Fn(usize) -> bool,
    ) -> Result<(), Stop> {
        let mut list = self.store.list(sort, &[]);
        for (place, part) in self.stack.split_off(start).into_iter().enumerate() {
            let next = if is_list(place) { part } else { self.store.list(sort, &[part]) };
            list = self.part("LIST.concat", &[list, next], part)?;
        }
        self.stack.push(list);
        Ok(())
    }

    /// Builds the current call again. Its arguments are still in the first registers.
    fn build_call(&mut self, symbol: SymbolId, count: u32) -> TermId {
        self.stack.truncate(self.base + count as usize);
        self.build(symbol, count)
    }

    /// Takes the map or the set from the top of the stack that the next instruction changes.
    fn pop_collection(&mut self) -> Result<Collection, Stop> {
        let term = self.pop();
        match self.store.view(term) {
            View::Map(collection) | View::Set(collection) => Ok(collection),
            _ => Err(Stop::Unknown(term)),
        }
    }

    fn insert(&mut self, fresh: bool) -> Result<(), Stop> {
        let (value, key, term) = (self.pop(), self.pop(), self.pop());
        let map = match self.store.view(term) {
            View::Map(map) if fresh && self.store.get(map, key).is_some() => {
                // Two maps with a common key can't be put together.
                return Err(Stop::Undefined(key));
            }
            View::Map(map) if !fresh || self.certainly_new(map, key).is_ok() => map,
            view => {
                let unknown = if matches!(view, View::Map(_)) { key } else { term };
                if fresh && self.part("MAP.in_keys", &[key, term], unknown)? == TermId::TRUE {
                    return Err(Stop::Undefined(key));
                }
                let map = self.part("MAP.update", &[term, key, value], unknown)?;
                self.stack.push(map);
                return Ok(());
            }
        };
        let map = self.store.insert_entry(map, key, value);
        self.stack.push(map);
        Ok(())
    }

    fn insert_item(&mut self) -> Result<(), Stop> {
        let item = self.pop();
        let set = self.pop_collection()?;
        if !self.store.contains(set, item) {
            self.certainly_new(set, item)?;
        }
        let set = self.store.insert_item(set, item);
        self.stack.push(set);
        Ok(())
    }

    /// Stops if a key that isn't in a collection could be equal to one that is.
    fn certainly_new(&self, collection: Collection, key: TermId) -> Result<(), Stop> {
        let unknown = collection.size > 0
            && (self.store.has_unknowns(key) || self.store.has_unknown_keys(collection));
        if unknown { Err(Stop::Unknown(key)) } else { Ok(()) }
    }

    fn remove(&mut self) -> Result<(), Stop> {
        let key = self.pop();
        let term = *self.stack.last().expect("the compiler puts a collection there first");
        if self.is_unknown(term) {
            let rest = self.part("MAP.remove", &[term, key], term)?;
            self.pop();
            self.stack.push(rest);
            return Ok(());
        }
        let collection = self.pop_collection()?;
        let rest = match self.store.view(term) {
            View::Set(_) => self.store.remove_item(collection, key),
            _ => self.store.remove_entry(collection, key),
        };
        if let View::Set(rest) = self.store.view(rest) {
            // Two unknown items may turn out to be the same one, and then both of them have to go.
            // The keys of a map are known to be different.
            self.certainly_new(rest, key)?;
        }
        self.stack.push(rest);
        Ok(())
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
        let mut result = (builtin.run)(&mut call);
        if result == Err(Problem::Unknown) {
            result = self.unknown_result(builtin.hook, count as usize, sort, width);
        }
        let result = match result {
            Ok(result) => result,
            Err(Problem::TooLarge) => return Err(Stop::Limit(Limit::Memory)),
            Err(problem) => {
                let term = self.build(symbol, count);
                return Err(match problem {
                    Problem::Undefined => Stop::Undefined(term),
                    Problem::Depends(condition) => Stop::Unknown(condition),
                    _ => Stop::Unknown(term),
                });
            }
        };
        if !self.engine.definition().has_sort_for(self.store, result) {
            return Err(Stop::Unsupported(symbol));
        }
        self.stack.truncate(args);
        self.stack.push(result);
        Ok(())
    }
}

/// Calls, steps and limits.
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
        let Some(Frame { code, next, base, choices }) = self.frames.pop() else {
            return Err(result);
        };
        self.drop_choices(choices);
        self.stack.truncate(self.base);
        self.stack.push(result);
        self.base = base;
        Ok((code, next))
    }

    /// Moves the parts of the next configuration to the first registers.
    fn start_step(&mut self) -> Result<(), Stop> {
        self.depth += 1;
        if let Some(unknowns) = self.unknowns.as_mut() {
            unknowns.stepped();
        }
        self.drop_choices(0);
        let next = self.stack.len() - self.parts;
        self.stack.copy_within(next.., 0);
        self.stack.truncate(next);
        if self.store.bytes_used() >= self.collect_at {
            // Whatever the last step has left in the registers isn't needed any more.
            self.stack[self.parts..].fill(TermId::FALSE);
            self.collect()?;
        }
        Ok(())
    }

    /// Ends a run in the configuration whose parts are in the first registers.
    fn configuration(&mut self, finished: bool) -> End {
        let term = self.code.outline.build(self.store, &self.stack[..self.parts]);
        End::Configuration { term, finished }
    }

    /// Throws away the terms that nothing needs any more, once there are enough of them.
    fn collect(&mut self) -> Result<(), Stop> {
        if self.store.bytes_used() < self.collect_at {
            return Ok(());
        }
        let (entries, found) = (self.stack.len(), self.stack.len() + self.entries.len());
        self.stack.append(&mut self.entries);
        self.stack.append(&mut self.found);
        self.store.collect(self.kept, &mut self.stack, &mut self.spare);
        self.found = self.stack.split_off(found);
        self.entries = self.stack.split_off(entries);
        // While it is cleaned up, there are two copies of what is needed. So a store may only fill
        // half of the memory, and it has to have some room left afterwards.
        self.collect_at = next_cleanup(self.store, self.limits);
        if self.store.bytes_used() > self.limits.memory / 2 / 4 * 3 {
            Err(Stop::Limit(Limit::Memory))
        } else {
            Ok(())
        }
    }

    pub(crate) fn limits(&self) -> Limits {
        self.limits
    }

    /// How many steps this run may still take.
    pub(crate) fn left(&self) -> Left {
        let applied = self.limits.steps.saturating_sub(self.applied);
        Left { steps: self.most_depth - self.depth, applied }
    }

    /// Takes over a configuration from another store.
    pub(crate) fn take(&mut self, store: &Store, configuration: TermId) -> TermId {
        let mut configuration = [configuration];
        self.store.import(store, &mut configuration);
        configuration[0]
    }

    /// Counts steps that were taken elsewhere.
    pub(crate) fn pass(&mut self, before: Left, after: Left) {
        self.depth += before.steps - after.steps;
        self.applied += before.applied - after.applied;
    }

    pub(crate) fn check_limits(&mut self) -> Result<(), Stop> {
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
