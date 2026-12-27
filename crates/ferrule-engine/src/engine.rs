//! What the other crates see: a compiled definition and what can be asked of it.

use crate::code::{Code, Instruction};
use crate::compile::{Compiler, Refusal, name};
use crate::expression::{Expression, Finished};
use crate::machine::{End, Machine};
use crate::replay::Replay;
use crate::tree::Goal;
use crate::unknowns::{Partial, Pause, Unknowns};
use ferrule_kore::{Definition, SortKind};
use ferrule_term::{SortId, Store, SymbolId, TermId};
use std::collections::{HashMap, HashSet};
use std::fmt::{self, Display, Formatter};
use std::sync::OnceLock;
use std::time::Duration;

/// A definition whose rules are compiled. It never changes, so threads can share it.
pub struct Engine {
    definition: Definition,
    code: Code,
    /// The rewrite rules once more, so that all of them are tried. Only a search needs that.
    search: OnceLock<Result<Code, Refusal>>,
    names: Vec<String>,
    /// For each symbol, the sort of its result, and the width if that is a machine integer.
    results: Vec<(SortId, u32)>,
}

/// What a program gets besides itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input<'a> {
    /// What it can read from its standard input.
    Text(&'a str),
    /// The value of `$INPUT` in the configuration.
    Term(TermId),
}

/// What a question may use. If it needs more, it stops.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Limits {
    /// How many rules may be applied, those of functions included.
    pub steps: u64,
    /// How much time may pass.
    pub time: Duration,
    /// How many bytes its terms may take.
    pub memory: usize,
}

impl Default for Limits {
    /// Any number of steps, any time, and 1 GiB.
    fn default() -> Limits {
        Limits { steps: u64::MAX, time: Duration::MAX, memory: 1 << 30 }
    }
}

/// One of the [`Limits`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Limit {
    /// The number of rules.
    Steps,
    /// The time.
    Time,
    /// The memory.
    Memory,
}

/// Why a question has no answer. The terms are in the store of the question.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    /// It needs more than it may use.
    Limit(Limit),
    /// The caller has asked to stop.
    Interrupted,
    /// A function isn't defined for these arguments.
    Undefined(TermId),
    /// What happens next depends on this term, which isn't known.
    Unknown(TermId),
    /// Ferrule can't compute this symbol.
    Unsupported(SymbolId),
}

impl Stop {
    /// The reason in words.
    pub fn explain<'d>(self, definition: &'d Definition, store: &'d Store) -> impl Display + 'd {
        Explained { stop: self, definition, store }
    }
}

struct Explained<'d> {
    stop: Stop,
    definition: &'d Definition,
    store: &'d Store,
}

impl Display for Explained<'_> {
    fn fmt(&self, out: &mut Formatter) -> fmt::Result {
        let print = |term| self.definition.print(self.store, term);
        match self.stop {
            Stop::Limit(Limit::Steps) => out.write_str("the limit on steps was reached"),
            Stop::Limit(Limit::Time) => out.write_str("the limit on time was reached"),
            Stop::Limit(Limit::Memory) => out.write_str("the limit on memory was reached"),
            Stop::Interrupted => out.write_str("it was interrupted"),
            Stop::Undefined(term) => write!(out, "this has no value: {}", print(term)),
            Stop::Unknown(term) => write!(out, "this isn't known: {}", print(term)),
            Stop::Unsupported(symbol) => {
                write!(out, "{} isn't supported", name(self.definition, symbol))?;
                match &self.definition.symbol(symbol).hook {
                    Some(hook) => write!(out, " (it is the built-in operation {hook})"),
                    None => out.write_str(" (it has no rules)"),
                }
            }
        }
    }
}

/// Where a run has ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Run {
    /// The last configuration.
    pub term: TermId,
    /// How many rewrite rules were applied to get there.
    pub steps: u64,
    /// Whether no rule fits it. If not, the run has only reached the depth that was asked for.
    pub finished: bool,
}

/// How far to go.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Reach {
    /// The most rewrite rules to apply one after the other.
    pub depth: u64,
    /// The most endings to look for.
    pub endings: usize,
}

impl Default for Reach {
    /// To every end.
    fn default() -> Reach {
        Reach { depth: u64::MAX, endings: usize::MAX }
    }
}

/// Answers whether the caller wants to stop. It is asked often, but not for every step.
pub type Interrupted<'a> = &'a mut dyn FnMut() -> bool;

impl Engine {
    /// Compiles the rules of a definition.
    pub fn new(definition: Definition) -> Result<Engine, Refusal> {
        let code = Compiler::compile(&definition, Goal::Step)?;
        let symbols = 0..u32::try_from(definition.symbols.len()).expect("they have numbers");
        let names = symbols.map(|symbol| name(&definition, SymbolId(symbol))).collect();
        let result = |symbol: &ferrule_kore::Symbol| match definition.sort(symbol.result).kind {
            SortKind::Bits(width) => (symbol.result, width),
            _ => (symbol.result, 0),
        };
        let results = definition.symbols.iter().map(result).collect();
        Ok(Engine { definition, code, search: OnceLock::new(), names, results })
    }

    /// The definition that this runs.
    pub fn definition(&self) -> &Definition {
        &self.definition
    }

    /// The name of each symbol, by its number.
    pub fn names(&self) -> &[String] {
        &self.names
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

    /// The first configuration of a program. A whole configuration is its own start. Functions in
    /// the result are still to be computed.
    pub fn start(
        &self,
        store: &mut Store,
        program: TermId,
        input: Input,
    ) -> Result<TermId, &'static str> {
        let definition = &self.definition;
        let top = definition.initializer.map(|initializer| definition.symbol(initializer).result);
        if top == Some(definition.sort_of(store, program)) {
            let given = "a whole configuration already has its input";
            return if input == Input::Text("") { Ok(program) } else { Err(given) };
        }
        let (name, input) = match input {
            // Input and output stay inside the configuration, so nothing can touch the system.
            Input::Text(text) => ("STDIN", store.string(text)),
            Input::Term(_) if !definition.asks_for("INPUT") => {
                return Err("the configuration of this definition has no $INPUT");
            }
            Input::Term(term) => ("INPUT", term),
        };
        let values = [("PGM", program), (name, input), ("IO", store.string("off"))];
        definition.start(store, &values).ok_or("the definition has no configuration")
    }

    /// Computes every function in a term.
    pub fn evaluate(
        &self,
        store: &mut Store,
        term: TermId,
        limits: Limits,
        interrupted: Interrupted,
    ) -> Result<TermId, Stop> {
        let (code, registers) = self.input(store, term);
        Machine::new(self, &self.code, store, limits, interrupted).value(&code, registers)
    }

    /// Compiles an input, whose finished parts have to be in registers.
    fn input(&self, store: &Store, term: TermId) -> (Vec<Instruction>, Vec<TermId>) {
        let expression = Expression {
            definition: &self.definition,
            ways: &self.code.ways,
            store,
            found: HashMap::new(),
            finished: Finished::Registers(Vec::new()),
        };
        let mut code = Vec::new();
        let registers = expression.compile(term, &mut code);
        code.push(Instruction::Return);
        (code, registers.expect("an input has no variables that could be missing"))
    }

    /// Applies rewrite rules to a configuration, one after the other, until none fits or `depth`
    /// of them were applied. Functions in the configuration are computed first.
    pub fn run(
        &self,
        store: &mut Store,
        configuration: TermId,
        depth: u64,
        limits: Limits,
        interrupted: Interrupted,
    ) -> Result<Run, Stop> {
        let (code, registers) = self.input(store, configuration);
        let mut machine = Machine::new(self, &self.code, store, limits, interrupted);
        let term = machine.value(&code, registers)?;
        if depth == 0 {
            return Ok(Run { term, steps: 0, finished: false });
        }
        let mut replay =
            Replay::new(self, configuration).filter(|_| !machine.store.has_unknowns(term));
        let mut term = term;
        loop {
            machine.most_depth = replay.as_ref().map_or(depth, |replay| depth.min(replay.next()));
            let end = machine.rewrite(term)?;
            let End::Configuration { term: last, finished } = end else {
                unreachable!("only a search ends in another way")
            };
            term = last;
            if let Some(replay) = replay.as_mut().filter(|_| !finished && machine.depth < depth) {
                machine.most_depth = depth;
                term = replay.go_on(&mut machine, term)?;
            }
            if finished || machine.depth == depth {
                return Ok(Run { term, steps: machine.depth, finished });
            }
        }
    }

    /// Like [`Engine::evaluate`], but with unknown values.
    pub fn evaluate_unknown(
        &self,
        store: &mut Store,
        term: TermId,
        limits: Limits,
        interrupted: Interrupted,
        unknowns: &mut dyn Unknowns,
    ) -> Result<TermId, Stop> {
        let (code, registers) = self.input(store, term);
        let machine = Machine::new(self, &self.code, store, limits, interrupted);
        let mut machine = machine.with_unknowns(unknowns);
        machine.value(&code, registers).map_err(|stop| machine.reason(stop))
    }

    /// Applies rewrite rules to a configuration without functions, until none fits, `depth` of them
    /// were applied, or an unknown value has to be known.
    pub fn explore(
        &self,
        store: &mut Store,
        configuration: TermId,
        depth: u64,
        limits: Limits,
        interrupted: Interrupted,
        unknowns: &mut dyn Unknowns,
    ) -> Result<Partial, Stop> {
        let machine = Machine::new(self, &self.code, store, limits, interrupted);
        let mut machine = machine.with_unknowns(unknowns);
        machine.most_depth = depth;
        let (term, pause) = match machine.rewrite(configuration) {
            Ok(End::Configuration { term, finished: true }) => (term, Pause::Finished),
            Ok(End::Configuration { term, finished: false }) => (term, Pause::Depth),
            Ok(_) => unreachable!("only a search ends in another way"),
            Err(stop) => match machine.reason(stop) {
                // The first step may have stopped before it has taken the configuration apart.
                Stop::Unknown(term) if machine.depth == 0 => (configuration, Pause::Depends(term)),
                Stop::Unknown(term) => (machine.before_step(), Pause::Depends(term)),
                stop => return Err(stop),
            },
        };
        Ok(Partial { term, steps: machine.depth, applied: machine.applied, pause })
    }

    /// Every configuration that one rule makes of this one, whichever rule is tried first. None if no
    /// rule fits. It needs a configuration without functions.
    pub fn successors(
        &self,
        store: &mut Store,
        configuration: TermId,
        limits: Limits,
        interrupted: Interrupted,
        unknowns: &mut dyn Unknowns,
    ) -> Result<Vec<TermId>, SearchError> {
        let machine = Machine::new(self, self.every_rule()?, store, limits, interrupted);
        let mut machine = machine.with_unknowns(unknowns);
        match machine.rewrite(configuration) {
            Ok(End::Found(found)) => Ok(found),
            Ok(_) => Ok(Vec::new()),
            Err(stop) => Err(machine.reason(stop).into()),
        }
    }

    /// The code that finds every rule that fits.
    fn every_rule(&self) -> Result<&Code, Refusal> {
        let compile = || Compiler::compile(&self.definition, Goal::AllSteps);
        self.search.get_or_init(compile).as_ref().map_err(Refusal::clone)
    }

    /// Follows every rule that fits, and gives every configuration in which that ends, or that is
    /// `reach.depth` steps away.
    // ponytail: a search never throws terms away, so its memory limit ends a very long one; clean
    // up between two configurations if that gets in the way.
    pub fn search(
        &self,
        store: &mut Store,
        configuration: TermId,
        reach: Reach,
        limits: Limits,
        interrupted: Interrupted,
    ) -> Result<Vec<TermId>, SearchError> {
        let start = self.evaluate(store, configuration, limits, interrupted)?;
        let mut machine = Machine::new(self, self.every_rule()?, store, limits, interrupted);
        machine.keep_everything();
        let mut seen = HashSet::from([start]);
        let (mut level, mut ends) = (vec![start], Vec::new());
        for _ in 0..reach.depth {
            let mut next = Vec::new();
            for configuration in std::mem::take(&mut level) {
                match machine.rewrite(configuration)? {
                    End::Found(found) => {
                        next.extend(found.into_iter().filter(|&it| seen.insert(it)))
                    }
                    _ => ends.push(configuration),
                }
                if ends.len() >= reach.endings {
                    return Ok(ends);
                }
            }
            level = next;
            if level.is_empty() {
                break;
            }
        }
        ends.extend(level);
        Ok(ends)
    }
}

/// Why a search has no answer.
#[derive(Clone, Debug)]
pub enum SearchError {
    /// It stopped on the way.
    Stop(Stop),
    /// The rules can't be compiled for a search.
    Refusal(Refusal),
}

impl From<Stop> for SearchError {
    fn from(stop: Stop) -> SearchError {
        SearchError::Stop(stop)
    }
}

impl From<Refusal> for SearchError {
    fn from(refusal: Refusal) -> SearchError {
        SearchError::Refusal(refusal)
    }
}
