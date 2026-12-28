//! Watches a run in which some things aren't known, and writes down what happens to them.

use super::collections::{evaluate, operate};
use crate::unknowns::Unknowns;
use ferrule_builtins::{Call, Outcome, Problem};
use ferrule_kore::Definition;
use ferrule_term::{Int, SortId, Store, SymbolId, TermId, View};
use hashbrown::{HashMap, HashSet};
use std::rc::Rc;

/// In one place, a program goes on with so many different pieces of its text before they are taken
/// apart.
const MOST_TEXTS: usize = 8;

/// An integer or a term in a recording.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Operand {
    /// The value with this number. The first ones are those in the holes at the start.
    Value(u32),
    Known(i64),
    KnownTerm(TermId),
}

/// What a value is in the run that is recorded. An integer is either: as long as nobody computes
/// with it, it is a term like all others.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Now {
    Integer(i64),
    Term(TermId),
    /// It can't be computed, or not as a small integer.
    Nothing,
}

/// What makes a new integer out of two.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Operation {
    Add,
    Sub,
    Mul,
    Tdiv,
    Tmod,
    Ediv,
    Emod,
    And,
    Or,
    Xor,
    Min,
    Max,
}

impl Operation {
    fn of(hook: &str) -> Option<Operation> {
        Some(match hook {
            "INT.add" => Operation::Add,
            "INT.sub" => Operation::Sub,
            "INT.mul" => Operation::Mul,
            "INT.tdiv" => Operation::Tdiv,
            "INT.tmod" => Operation::Tmod,
            "INT.ediv" => Operation::Ediv,
            "INT.emod" => Operation::Emod,
            "INT.and" => Operation::And,
            "INT.or" => Operation::Or,
            "INT.xor" => Operation::Xor,
            "INT.min" => Operation::Min,
            "INT.max" => Operation::Max,
            _ => return None,
        })
    }

    /// The result, unless it is too large or there is none.
    #[inline]
    pub(super) fn compute(self, a: i64, b: i64) -> Option<i64> {
        match self {
            Operation::Add => a.checked_add(b),
            Operation::Sub => a.checked_sub(b),
            Operation::Mul => a.checked_mul(b),
            Operation::Tdiv => a.checked_div(b),
            Operation::Tmod => a.checked_rem(b),
            Operation::Ediv => a.checked_div_euclid(b),
            Operation::Emod => a.checked_rem_euclid(b),
            Operation::And => Some(a & b),
            Operation::Or => Some(a | b),
            Operation::Xor => Some(a ^ b),
            Operation::Min => Some(a.min(b)),
            Operation::Max => Some(a.max(b)),
        }
    }

    fn divides(self) -> bool {
        matches!(self, Operation::Tdiv | Operation::Tmod | Operation::Ediv | Operation::Emod)
    }
}

/// What kind of constant a term is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Constant {
    /// An integer that is small enough to compute with.
    Integer,
    /// An integer that is too large for that.
    Wide,
    Text,
    Bytes,
}

impl Constant {
    pub(super) fn of(store: &Store, term: TermId) -> Option<Constant> {
        Some(match store.view(term) {
            View::Int(Int::Small(_)) => Constant::Integer,
            View::Int(Int::Big(_)) => Constant::Wide,
            View::String(_) => Constant::Text,
            View::Bytes(_) => Constant::Bytes,
            _ => return None,
        })
    }
}

/// Something that the run depended on. The same steps follow only if it has the same answer again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Check {
    pub(super) question: Question,
    pub(super) answer: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Question {
    Equal(Operand, Operand),
    Less(Operand, Operand),
    /// Whether two terms are the same.
    Same(Operand, Operand),
    /// Whether a term is this symbol applied to something.
    Symbol(Operand, SymbolId),
    /// Whether a map has a key.
    Has(Operand, Operand),
    /// Whether a term is a constant of this kind.
    Is(Operand, Constant),
    /// Whether a computed value has a result, which is small enough.
    Fits(Operand),
}

impl Question {
    /// What it is about.
    pub(super) fn needs(&self) -> impl Iterator<Item = Operand> + use<> {
        let mut own = *self;
        own.needs_mut().map(|operand| *operand).collect::<Vec<Operand>>().into_iter()
    }

    /// The same, to change it.
    pub(super) fn needs_mut(&mut self) -> impl Iterator<Item = &mut Operand> {
        let (a, b) = match self {
            Question::Equal(a, b)
            | Question::Less(a, b)
            | Question::Same(a, b)
            | Question::Has(a, b) => (a, Some(b)),
            Question::Symbol(a, _) | Question::Is(a, _) | Question::Fits(a) => (a, None),
        };
        std::iter::once(a).chain(b)
    }
}

/// A built-in operation, and what it needs to know besides its arguments.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) struct Called {
    pub(super) hook: &'static str,
    pub(super) sort: SortId,
    pub(super) width: u32,
}

/// Where a value comes from.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(super) enum Origin {
    /// It is in a hole at the start.
    Hole,
    Computed(Operation, [Operand; 2]),
    /// The result of a built-in operation on terms.
    Called(Called, Vec<Operand>),
    /// An argument of another term.
    Argument([Operand; 1], u32),
    /// The integer that a term is.
    Integer([Operand; 1]),
    /// The term for an integer.
    Term([Operand; 1]),
    /// A symbol applied to other terms.
    Built(SymbolId, Vec<Operand>),
    /// The value of a key in a map.
    Got([Operand; 2]),
    /// A map with a new value for a key.
    Put([Operand; 3]),
    /// A map without a key.
    Taken([Operand; 2]),
    /// How many items or entries something has.
    Size([Operand; 1]),
    /// An item of a list, counted from the end if the number is negative.
    Item([Operand; 1], i32),
    /// A list without so many items at each end.
    Range([Operand; 1], u32, u32),
    /// Items put together. If there is a `middle`, the last one of so many parts is a list itself.
    Joined {
        sort: SortId,
        parts: Vec<Operand>,
        middle: Option<usize>,
    },
}

impl Origin {
    /// The values that it needs.
    pub(super) fn needs(&self) -> &[Operand] {
        match self {
            Origin::Hole => &[],
            Origin::Computed(_, both) | Origin::Got(both) | Origin::Taken(both) => both,
            Origin::Argument(one, _)
            | Origin::Integer(one)
            | Origin::Term(one)
            | Origin::Size(one)
            | Origin::Item(one, _)
            | Origin::Range(one, ..) => one,
            Origin::Put(all) => all,
            Origin::Called(_, parts) | Origin::Built(_, parts) | Origin::Joined { parts, .. } => {
                parts
            }
        }
    }

    /// The same, to change them.
    pub(super) fn needs_mut(&mut self) -> &mut [Operand] {
        match self {
            Origin::Hole => &mut [],
            Origin::Computed(_, both) | Origin::Got(both) | Origin::Taken(both) => both,
            Origin::Argument(one, _)
            | Origin::Integer(one)
            | Origin::Term(one)
            | Origin::Size(one)
            | Origin::Item(one, _)
            | Origin::Range(one, ..) => one,
            Origin::Put(all) => all,
            Origin::Called(_, parts) | Origin::Built(_, parts) | Origin::Joined { parts, .. } => {
                parts
            }
        }
    }
}

/// What has happened so far.
pub(super) struct Recording<'r> {
    pub(super) definition: &'r Definition,
    pub(super) int: SortId,
    /// The text of the program that runs.
    text: Rc<HashSet<TermId>>,
    /// Where each value comes from. All recordings that start at a stop go on with the same list, so
    /// a number has the same meaning in all of them.
    pub(super) origins: Vec<Origin>,
    /// What each value is in the run that is recorded, if this run has needed it yet.
    now: Vec<Option<Now>>,
    numbers: HashMap<Origin, u32>,
    /// The term for a value, if more is known about it than that.
    pub(super) forms: HashMap<Operand, TermId>,
    pub(super) checks: Vec<Check>,
    answers: HashMap<Question, bool>,
    /// The checks of the earlier recordings from the same stop that have gone the same way until now.
    pub(super) earlier: Vec<Vec<Check>>,
}

impl<'r> Recording<'r> {
    /// Starts with these values in the holes, whose origins are the first ones.
    pub(super) fn new(
        definition: &'r Definition,
        int: SortId,
        text: Rc<HashSet<TermId>>,
        origins: Vec<Origin>,
        holes: Vec<Now>,
    ) -> Recording<'r> {
        let mut now: Vec<Option<Now>> = holes.into_iter().map(Some).collect();
        let numbers = origins.iter().cloned().zip(0..).skip(now.len()).collect();
        now.resize(origins.len(), None);
        Recording {
            definition,
            int,
            text,
            origins,
            now,
            numbers,
            forms: HashMap::new(),
            checks: Vec::new(),
            answers: HashMap::new(),
            earlier: Vec::new(),
        }
    }

    /// The term for a value.
    pub(super) fn term(store: &mut Store, sort: SortId, value: u32, is_wide: bool) -> TermId {
        let name = if is_wide { format!("w{value}") } else { value.to_string() };
        store.unknown(sort, &name, 0)
    }

    /// The term for a value of this sort, about which nothing else is known.
    pub(super) fn unread(&self, store: &mut Store, sort: SortId, value: u32) -> TermId {
        let is_wide = sort == self.int && !self.is_integer(Operand::Value(value));
        Recording::term(store, sort, value, is_wide)
    }

    /// The integer or the unknown value that a term stands for.
    fn single(store: &Store, term: TermId) -> Option<Operand> {
        match store.view(term) {
            View::Int(Int::Small(value)) => Some(Operand::Known(value)),
            View::Unknown { name, .. } => match store.view(name) {
                View::String(name) => name.trim_start_matches('w').parse().ok().map(Operand::Value),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn now(&self, operand: Operand) -> Now {
        match operand {
            Operand::Value(value) => self.now[value as usize].expect("it was needed before"),
            Operand::Known(value) => Now::Integer(value),
            Operand::KnownTerm(term) => Now::Term(term),
        }
    }

    fn is_integer(&self, operand: Operand) -> bool {
        matches!(self.now(operand), Now::Integer(_))
    }

    /// Whether an earlier recording has gone the same way until now.
    pub(super) fn is_known_way(&self) -> bool {
        !self.earlier.is_empty()
    }

    /// Remembers that the run depends on this answer.
    fn note(&mut self, store: &mut Store, question: Question, answer: bool) {
        // Another recording may have asked something else here, such as whether the term is another
        // symbol. The code asks that first, and the way goes on from the answer to it.
        while !self.answers.contains_key(&question) {
            let next = self.earlier.first().map_or(question, |checks| checks[0].question);
            next.needs().for_each(|operand| self.need(store, operand));
            let answer = if next == question { answer } else { self.answer(store, next) };
            let check = Check { question: next, answer };
            self.answers.insert(next, answer);
            self.checks.push(check);
            self.earlier.retain_mut(|checks| checks.len() > 1 && checks.remove(0) == check);
        }
    }

    fn answer(&self, store: &Store, question: Question) -> bool {
        let term = |operand| match self.now(operand) {
            Now::Term(term) => Some(term),
            Now::Integer(_) | Now::Nothing => None,
        };
        let view = |operand| term(operand).map(|term| store.view(term));
        match question {
            Question::Equal(a, b) | Question::Same(a, b) => self.now(a) == self.now(b),
            Question::Less(a, b) => match (self.now(a), self.now(b)) {
                (Now::Integer(a), Now::Integer(b)) => a < b,
                _ => unreachable!("only integers are compared like this"),
            },
            Question::Has(map, key) => match (view(map), self.now(key)) {
                (Some(View::Map(map)), Now::Term(key)) => store.get(map, key).is_some(),
                _ => unreachable!("only maps have keys"),
            },
            Question::Symbol(a, wanted) => {
                matches!(view(a), Some(View::App { symbol, .. }) if symbol == wanted)
            }
            Question::Is(a, kind) => {
                term(a).and_then(|term| Constant::of(store, term)) == Some(kind)
            }
            Question::Fits(value) => self.now(value) != Now::Nothing,
        }
    }

    /// Computes an operation on two small integers. None if it isn't one of these.
    fn apply_to_small(&mut self, hook: &str, call: &mut Call) -> Result<Option<TermId>, Problem> {
        let &[a, b] = call.args else { return Ok(None) };
        let both = (Recording::single(call.store, a), Recording::single(call.store, b));
        let (Some(a), Some(b)) = both else { return Ok(None) };
        if !self.is_integer(a) || !self.is_integer(b) {
            return Ok(None);
        }
        if let Some(operation) = Operation::of(hook) {
            let value = self.compute(call.store, operation, a, b)?;
            return Ok(value.map(|value| self.unread(call.store, self.int, value)));
        }
        let (question, wanted) = match hook {
            "INT.eq" => (Question::Equal(a, b), true),
            "INT.ne" => (Question::Equal(a, b), false),
            "INT.lt" => (Question::Less(a, b), true),
            "INT.ge" => (Question::Less(a, b), false),
            "INT.gt" => (Question::Less(b, a), true),
            "INT.le" => (Question::Less(b, a), false),
            _ => return Ok(None),
        };
        let answer = self.is_true(call.store, question);
        Ok(Some(TermId::from_bool(answer == wanted)))
    }

    /// The number of the value that comes from there.
    pub(super) fn value(&mut self, store: &mut Store, origin: Origin) -> u32 {
        let next = u32::try_from(self.origins.len()).expect("a recording is short");
        let value = *self.numbers.entry(origin.clone()).or_insert(next);
        if value == next {
            self.origins.push(origin);
            self.now.push(None);
        }
        self.need(store, Operand::Value(value));
        value
    }

    /// Finds out what a value is in this run, and before that whatever it is made of.
    fn need(&mut self, store: &mut Store, operand: Operand) {
        let mut open = vec![operand];
        while let Some(&next) = open.last() {
            let is_open = |operand: &Operand| matches!(operand, Operand::Value(value) if self.now[*value as usize].is_none());
            let (Operand::Value(value), true) = (next, is_open(&next)) else {
                open.pop();
                continue;
            };
            let origin = &self.origins[value as usize];
            let before = open.len();
            open.extend(origin.needs().iter().copied().filter(is_open));
            if open.len() == before {
                let origin = origin.clone();
                self.now[value as usize] = Some(self.evaluate(store, &origin));
            }
        }
    }

    /// Computes a value in the same way as the code does it.
    fn evaluate(&self, store: &mut Store, origin: &Origin) -> Now {
        let needs = origin.needs();
        if let (&Origin::Computed(operation, _), &[a, b]) = (origin, needs) {
            return match (self.now(a), self.now(b)) {
                (Now::Integer(a), Now::Integer(b)) => {
                    operation.compute(a, b).map_or(Now::Nothing, Now::Integer)
                }
                _ => unreachable!("only integers are computed with"),
            };
        }
        let parts: Vec<TermId> = needs.iter().map(|&part| self.now_term(store, part)).collect();
        match *origin {
            Origin::Hole | Origin::Computed(..) => unreachable!("it is known already"),
            Origin::Called(Called { hook, sort, width }, _) => {
                let run = ferrule_builtins::find(hook).expect("somebody has called it").run;
                run(&mut Call { store, args: &parts, sort, width, names: &[] })
                    .map_or(Now::Nothing, Now::Term)
            }
            Origin::Argument(_, place) => match store.view(parts[0]) {
                View::App { args, .. } => Now::Term(args[place as usize]),
                _ => unreachable!("its symbol was checked"),
            },
            Origin::Integer(_) => match store.view(parts[0]) {
                View::Int(Int::Small(value)) => Now::Integer(value),
                _ => unreachable!("it was checked to be an integer"),
            },
            Origin::Term(_) => Now::Term(parts[0]),
            Origin::Built(symbol, _) => Now::Term(store.app(symbol, &parts)),
            _ => evaluate(store, origin, &parts),
        }
    }

    /// The number of a value that this run has needed before.
    fn number(&self, origin: &Origin) -> Option<u32> {
        let number = self.numbers.get(origin).copied();
        number.filter(|&value| self.is_needed(value))
    }

    /// Whether this run has needed a value until now.
    pub(super) fn is_needed(&self, value: u32) -> bool {
        self.now[value as usize].is_some()
    }

    /// Computes with two small integers. None if the result isn't one.
    fn compute(
        &mut self,
        store: &mut Store,
        operation: Operation,
        a: Operand,
        b: Operand,
    ) -> Result<Option<u32>, Problem> {
        let is_zero = Question::Equal(b, Operand::Known(0));
        if operation.divides() && self.is_true(store, is_zero) {
            return Err(Problem::Undefined);
        }
        let value = self.value(store, Origin::Computed(operation, [a, b]));
        Ok(self.is_true(store, Question::Fits(Operand::Value(value))).then_some(value))
    }

    /// Computes a built-in operation on terms.
    fn call(&mut self, hook: &'static str, call: &mut Call) -> Option<TermId> {
        // These depend on nothing else than their arguments.
        let is_pure = ["INT.", "STRING."].iter().any(|start| hook.starts_with(start));
        if !is_pure && !matches!(hook, "MAP.keys" | "SET.in") {
            return None;
        }
        let args = call.args.iter().map(|&arg| self.whole(call.store, arg));
        let args = args.collect::<Option<Vec<Operand>>>()?;
        if let ("SET.in", Some(&Origin::Called(Called { hook: "MAP.keys", .. }, ref map))) =
            (hook, args.last().and_then(|&set| self.origin(set)))
        {
            let map = map[0];
            let map = self.form(call.store, map);
            return operate(self, call.store, "MAP.in_keys", &[call.args[0], map]);
        }
        ferrule_builtins::find(hook)?;
        let (sort, width) = (call.sort, call.width);
        let value = self.value(call.store, Origin::Called(Called { hook, sort, width }, args));
        if !self.is_true(call.store, Question::Fits(Operand::Value(value))) {
            return None;
        }
        let result = self.now_term(call.store, Operand::Value(value));
        Some(match call.store.view(result) {
            View::Int(_) | View::Bool(_) => self.found(call.store, sort, value),
            _ => self.unknown(call.store, sort, value),
        })
    }

    /// Finds out more about everything unknown inside `term`. None if nothing in it is unknown, or if
    /// everything that can be said about it is known already.
    pub(super) fn look_at(
        &mut self,
        store: &mut Store,
        configuration: TermId,
        term: TermId,
    ) -> Option<TermId> {
        let mut unknowns = Vec::new();
        store.replace_unknowns(term, &mut |_, unknown| {
            unknowns.push(unknown);
            unknown
        });
        let mut is_new = false;
        for unknown in unknowns {
            let value = Recording::single(store, unknown)?;
            let mut form = self.look_inside(store, value)?;
            if form == unknown {
                // The kind of a constant doesn't say enough.
                form = self.now_term(store, value);
                self.note(store, Question::Same(value, Operand::KnownTerm(form)), true);
            }
            is_new |= self.forms.insert(value, form) != Some(form);
        }
        is_new.then(|| self.resolve(store, configuration))
    }

    /// The term with everything in it that is known by now.
    pub(super) fn resolve(&self, store: &mut Store, term: TermId) -> TermId {
        let new = &mut |store: &mut Store, unknown| {
            let form = Recording::single(store, unknown).and_then(|value| self.forms.get(&value));
            match form {
                Some(&form) if form != unknown => self.resolve(store, form),
                _ => unknown,
            }
        };
        store.replace_unknowns(term, new).expect("different keys were compared")
    }

    /// With how many terms a value was compared already.
    fn others(&self, value: Operand) -> usize {
        let is_other =
            |check: &&Check| matches!(check.question, Question::Same(own, _) if own == value);
        self.checks.iter().filter(is_other).count()
    }

    /// What a value is. Its arguments, if it has any, stay unknown. For a constant, that is a value of
    /// the sort that it has.
    pub(super) fn look_inside(&mut self, store: &mut Store, value: Operand) -> Option<TermId> {
        let term = match self.now(value) {
            Now::Integer(now) => {
                self.is_true(store, Question::Equal(value, Operand::Known(now)));
                return Some(store.small_int(now));
            }
            Now::Term(term) => term,
            Now::Nothing => return None,
        };
        if let (Some(kind), Operand::Value(mut number)) = (Constant::of(store, term), value) {
            self.note(store, Question::Is(value, kind), true);
            if kind == Constant::Integer {
                number = self.value(store, Origin::Integer([value]));
            }
            let sort = self.sort_of(store, term);
            return Some(self.unread(store, sort, number));
        }
        let is_text = self.text.contains(&term) && self.others(value) < MOST_TEXTS;
        let symbol = match store.view(term) {
            View::App { symbol, args } if !is_text && !args.is_empty() => symbol,
            // Something large is never the same twice.
            View::Map(all) | View::Set(all) if all.size > 0 => return None,
            View::List { items, .. } if !items.is_empty() => return None,
            _ => {
                self.note(store, Question::Same(value, Operand::KnownTerm(term)), true);
                return Some(term);
            }
        };
        self.note(store, Question::Symbol(value, symbol), true);
        let definition = self.definition;
        let arguments = definition.symbol(symbol).args.iter().zip(0..);
        let arguments = arguments.map(|(&sort, place)| {
            let argument = self.value(store, Origin::Argument([value], place));
            // An unknown of this sort has to be an integer that can be computed with.
            match sort == self.int {
                true => self.look_inside(store, Operand::Value(argument)),
                false => Some(self.unknown(store, sort, argument)),
            }
        });
        let arguments: Option<Vec<TermId>> = arguments.collect();
        Some(store.app(symbol, &arguments?))
    }

    /// The integer or the term that goes into a hole.
    pub(super) fn operand(
        &mut self,
        store: &mut Store,
        term: TermId,
        integer: bool,
    ) -> Option<Operand> {
        let operand = self.whole(store, term)?;
        if integer { self.integer(store, operand) } else { Some(operand) }
    }

    /// The integer that a term stands for, if it is certain that it is one.
    pub(super) fn integer(&self, store: &Store, term: Operand) -> Option<Operand> {
        match (term, self.origin(term)) {
            (_, Some(&Origin::Term([integer]))) => Some(integer),
            (Operand::Value(_), _) => self.number(&Origin::Integer([term])).map(Operand::Value),
            (Operand::KnownTerm(term), _) => match store.view(term) {
                View::Int(Int::Small(value)) => Some(Operand::Known(value)),
                _ => None,
            },
            _ => None,
        }
    }

    /// What a term stands for, as a term. None if it can't be built again.
    pub(super) fn whole(&mut self, store: &mut Store, term: TermId) -> Option<Operand> {
        if !store.has_unknowns(term) {
            return Some(Operand::KnownTerm(term));
        }
        let whole = match Recording::single(store, term) {
            Some(integer) if self.is_integer(integer) => {
                if let Some(&Origin::Integer([whole])) = self.origin(integer) {
                    return Some(whole);
                }
                Operand::Value(self.value(store, Origin::Term([integer])))
            }
            Some(whole) => whole,
            None => stacker::maybe_grow(64 << 10, 1 << 20, || self.composed(store, term))?,
        };
        self.forms.entry(whole).or_insert(term);
        Some(whole)
    }

    /// The term that somebody has taken these parts from, if they are all of its parts.
    fn unchanged(&self, symbol: SymbolId, parts: &[Operand]) -> Option<Operand> {
        let whole = parts.iter().find_map(|&part| match self.origin(part) {
            Some(&Origin::Argument([whole], _)) => Some(whole),
            _ => None,
        })?;
        let is_own = |(place, &part): (u32, &Operand)| {
            let own = self.number(&Origin::Argument([whole], place));
            own.is_some_and(|own| {
                let own = Operand::Value(own);
                own == part || self.answers.get(&Question::Same(own, part)) == Some(&true)
            })
        };
        let is_same = self.answers.get(&Question::Symbol(whole, symbol)) == Some(&true)
            && (0..).zip(parts).all(is_own);
        is_same.then_some(whole)
    }

    /// The same for a term that has something unknown inside.
    fn composed(&mut self, store: &mut Store, term: TermId) -> Option<Operand> {
        match store.view(term) {
            View::App { symbol, args } => {
                let args = args.to_vec();
                let parts = args.into_iter().map(|part| self.whole(store, part));
                let parts = parts.collect::<Option<Vec<Operand>>>()?;
                if let Some(whole) = self.unchanged(symbol, &parts) {
                    return Some(whole);
                }
                Some(Operand::Value(self.value(store, Origin::Built(symbol, parts))))
            }
            View::Map(_) => self.whole_map(store, term),
            View::List { .. } => self.whole_list(store, term),
            _ => None,
        }
    }

    /// The term for something, in which as much is known as possible.
    pub(super) fn form(&self, store: &mut Store, whole: Operand) -> TermId {
        match (self.forms.get(&whole), whole) {
            (Some(&form), _) => self.resolve(store, form),
            (None, Operand::KnownTerm(form)) => form,
            (None, Operand::Known(value)) => store.small_int(value),
            (None, Operand::Value(value)) => {
                let now = self.now_term(store, whole);
                let sort = self.definition.sort_of(store, now);
                self.unread(store, sort, value)
            }
        }
    }

    /// The term for a value of this sort.
    pub(super) fn unknown(&mut self, store: &mut Store, sort: SortId, value: u32) -> TermId {
        let term = self.unread(store, sort, value);
        if !self.is_integer(Operand::Value(value)) {
            self.forms.insert(Operand::Value(value), term);
        }
        term
    }

    /// Whether two terms are equal. That may depend on several integers inside them.
    fn are_equal(&mut self, store: &mut Store, a: TermId, b: TermId) -> Option<bool> {
        if a == b || !store.may_be_equal(a, b) {
            return Some(a == b);
        }
        if let [View::App { args, .. }, View::App { args: others, .. }] =
            [a, b].map(|it| store.view(it))
        {
            let (args, others) = (args.to_vec(), others.to_vec());
            let mut pairs = args.into_iter().zip(others);
            // The first difference is enough. So is the first pair about which nothing can be said.
            let end = pairs.find_map(|(a, b)| match self.are_equal(store, a, b) {
                Some(true) => None,
                other => Some(other),
            });
            return end.unwrap_or(Some(true));
        }
        let (a, b) = (self.whole(store, a)?, self.whole(store, b)?);
        let question = match (self.integer(store, a), self.integer(store, b)) {
            (Some(a), Some(b)) => Question::Equal(a, b),
            _ => Question::Same(a, b),
        };
        Some(self.is_true(store, question))
    }

    /// What something is in the run that is recorded, as a term.
    pub(super) fn now_term(&self, store: &mut Store, operand: Operand) -> TermId {
        match self.now(operand) {
            Now::Integer(value) => store.small_int(value),
            Now::Term(term) => term,
            Now::Nothing => unreachable!("nobody goes on with it"),
        }
    }

    /// Where something comes from, unless it is known.
    pub(super) fn origin(&self, operand: Operand) -> Option<&Origin> {
        match operand {
            Operand::Value(value) => Some(&self.origins[value as usize]),
            _ => None,
        }
    }

    pub(super) fn sort_of(&self, store: &Store, term: TermId) -> SortId {
        self.definition.sort_of(store, term)
    }

    /// Answers a question, and remembers that the run depends on it if it isn't about constants.
    pub(super) fn is_true(&mut self, store: &mut Store, question: Question) -> bool {
        let answer = self.answer(store, question);
        let mut depends = question.needs().any(|operand| matches!(operand, Operand::Value(_)));
        if let Question::Equal(a, b) | Question::Same(a, b) = question {
            depends &= a != b;
        }
        if depends {
            self.note(store, question, answer);
        }
        answer
    }
}

impl Unknowns for Recording<'_> {
    fn apply(&mut self, hook: &'static str, call: &mut Call) -> Outcome {
        if ["MAP.", "LIST."].iter().any(|start| hook.starts_with(start)) && hook != "MAP.keys" {
            return operate(self, call.store, hook, call.args).ok_or(Problem::Unknown);
        }
        if let ("KEQUAL.eq" | "KEQUAL.ne", &[a, b]) = (hook, call.args) {
            let equal = self.are_equal(call.store, a, b).ok_or(Problem::Unknown)?;
            return Ok(TermId::from_bool(equal == (hook == "KEQUAL.eq")));
        }
        match self.apply_to_small(hook, call)? {
            Some(result) => Ok(result),
            None => self.call(hook, call).ok_or(Problem::Unknown),
        }
    }

    fn part(&mut self, hook: &'static str, call: &mut Call) -> Outcome {
        self.apply(hook, call)
    }

    /// Every comparison is decided at once, so there are no unknown Booleans.
    fn decide(&mut self, _: &Store, _: TermId) -> Option<bool> {
        None
    }
}
