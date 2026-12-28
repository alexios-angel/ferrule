//! Watches a run in which some things aren't known, and writes down what happens to them.

use super::collections::evaluate;
use super::values::{Called, Check, Constant, Now, Operand, Origin, Question};
use ferrule_builtins::Call;
use ferrule_kore::Definition;
use ferrule_term::{Int, SortId, Store, SymbolId, TermId, View};
use hashbrown::{HashMap, HashSet};
use std::rc::Rc;

mod lists;
mod maps;
mod operations;

/// In one place, a program goes on with so many different pieces of its text before they are taken
/// apart.
const MOST_TEXTS: usize = 8;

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
