//! Recordings as code that works on integers, and builds terms only where a stop needs them.

use super::Stopover;
use super::facts::Facts;
use super::record::{Called, Check, Operand, Operation, Origin, Question};
use super::young::{Word, Young, integer_word, to_integer, to_word};
use ferrule_builtins::{Call, Outcome};
use ferrule_term::{Int, SortId, Store, SymbolId, TermId, View};
use hashbrown::{HashMap, HashSet};

type Register = u32;
type Pc = u32;

/// One way from a stop to the next one.
pub(super) struct Path {
    pub(super) checks: Vec<Check>,
    /// The stop at its end, and what is in the holes of that.
    pub(super) to: usize,
    pub(super) holes: Vec<Operand>,
    pub(super) steps: u64,
    /// How many rules were applied, those of functions included.
    pub(super) applied: u64,
}

#[derive(Clone, Copy)]
enum Instruction {
    /// Goes on with the next instruction if the result is small enough.
    Compute {
        operation: Operation,
        a: Register,
        b: Register,
        to: Register,
        otherwise: Pc,
    },
    /// Computes a built-in operation on terms. Goes on with the next instruction if there is a result.
    Call {
        run: fn(&mut Call) -> Outcome,
        arguments: (u32, u32),
        sort: SortId,
        width: u32,
        to: Register,
        otherwise: Pc,
    },
    /// Goes on with the next instruction if the answer is yes.
    Equal {
        a: Register,
        b: Register,
        otherwise: Pc,
    },
    /// The same for terms.
    Same {
        a: Register,
        b: Register,
        otherwise: Pc,
    },
    Less {
        a: Register,
        b: Register,
        otherwise: Pc,
    },
    /// Whether a term is this symbol applied to something.
    Symbol {
        term: Register,
        symbol: SymbolId,
        otherwise: Pc,
    },
    /// Whether a term is a small integer.
    IsInteger {
        term: Register,
        otherwise: Pc,
    },
    /// Whether a term is an integer that isn't small.
    IsWide {
        term: Register,
        otherwise: Pc,
    },
    /// Puts an argument of a term into a register.
    Argument {
        term: Register,
        place: u32,
        to: Register,
    },
    /// Between a small integer and its term.
    Integer {
        term: Register,
        to: Register,
    },
    Term {
        integer: Register,
        to: Register,
    },
    /// Builds a term. Its arguments are listed apart.
    Build {
        symbol: SymbolId,
        arguments: (u32, u32),
        to: Register,
    },
    /// The same for a list. The part at `middle`, counted from one, is a list itself; 0 if none is.
    Join {
        sort: SortId,
        arguments: (u32, u32),
        middle: u32,
        to: Register,
    },
    /// Finds a key in a map, and puts its value into a register.
    Has {
        map: Register,
        key: Register,
        to: Register,
        otherwise: Pc,
    },
    /// Gives a key in a map a new value.
    Put {
        map: Register,
        key: Register,
        value: Register,
        to: Register,
    },
    /// Takes a key out of a map.
    Remove {
        map: Register,
        key: Register,
        to: Register,
    },
    /// How many entries or items something has.
    Size {
        of: Register,
        to: Register,
    },
    /// An item of a list, counted from the end if the number is negative.
    Item {
        list: Register,
        place: i32,
        to: Register,
    },
    /// A list without so many items at each end.
    Range {
        list: Register,
        front: u32,
        back: u32,
        to: Register,
    },
    /// Leaves if fewer steps are left. Nothing has changed until here.
    Take {
        steps: u64,
        applied: u64,
    },
    Move {
        from: Register,
        to: Register,
    },
    /// Goes on at another stop.
    Go {
        stop: u32,
    },
    /// Nobody has come this way yet.
    New,
}

/// Why the code has ended. The integers in the holes are those of the last stop.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Exit {
    New,
    /// Fewer steps are left than it takes to the next stop.
    Limit,
    /// It is time to look at the clock.
    Pause,
}

/// How many steps may still be taken.
#[derive(Clone, Copy)]
pub(crate) struct Left {
    pub(crate) steps: u64,
    pub(crate) applied: u64,
}

impl Left {
    /// Takes off some steps. False if there aren't enough of them.
    fn take(&mut self, steps: u64, applied: u64) -> bool {
        let is_enough = self.steps >= steps && self.applied >= applied;
        if is_enough {
            self.steps -= steps;
            self.applied -= applied;
        }
        is_enough
    }
}

/// The place in the code that nobody has come to yet.
const NEW: Pc = 0;

/// The code for all stops, and the registers that they share.
pub(super) struct Program {
    code: Vec<Instruction>,
    /// Where the code of each stop starts, and where the code starts that relies on its facts.
    starts: Vec<Pc>,
    later_starts: Vec<Pc>,
    /// The register of each hole.
    holes: Vec<Vec<Register>>,
    registers: Vec<Word>,
    integers: HashMap<i64, Register>,
    terms: HashMap<TermId, Register>,
    /// The registers that `Build` and others take their arguments from.
    arguments: Vec<Register>,
    young: Young,
    /// Registers for what is only needed until the next stop.
    spares: Vec<Register>,
    /// The code stops for a cleanup when the store has this many bytes.
    pub(super) most_bytes: usize,
    /// The same for the young terms.
    pub(super) most_young: usize,
    /// The code also stops after it has passed so many stops.
    pub(super) most_passes: u32,
}

impl Default for Program {
    fn default() -> Program {
        Program {
            code: vec![Instruction::New],
            starts: Vec::new(),
            later_starts: Vec::new(),
            holes: Vec::new(),
            registers: Vec::new(),
            integers: HashMap::new(),
            terms: HashMap::new(),
            arguments: Vec::new(),
            young: Young::default(),
            spares: Vec::new(),
            most_bytes: usize::MAX,
            most_young: usize::MAX,
            most_passes: u32::MAX,
        }
    }
}

impl Program {
    fn register(&mut self, value: Word) -> Register {
        self.registers.push(value);
        u32::try_from(self.registers.len() - 1).expect("the holes are counted")
    }

    /// Adds a stop. If the way there started at the stop `from`, whatever hasn't changed on the way
    /// stays in its register.
    pub(super) fn add_stop(&mut self, from: Option<usize>, holes: &[Operand]) -> usize {
        let mut taken = HashSet::new();
        let mut registers = Vec::new();
        for hole in holes {
            let old = match (from, *hole) {
                (Some(from), Operand::Value(value)) => self.holes[from].get(value as usize),
                _ => None,
            };
            let old = old.copied().filter(|&old| taken.insert(old));
            registers.push(old.unwrap_or_else(|| self.register(0)));
        }
        self.holes.push(registers);
        self.starts.push(NEW);
        self.later_starts.push(NEW);
        self.holes.len() - 1
    }

    fn end(&self) -> Pc {
        u32::try_from(self.code.len()).expect("the code is limited")
    }

    /// What is in the holes of a stop.
    pub(super) fn holes(&self, stop: usize) -> Vec<Word> {
        self.holes[stop].iter().map(|&hole| self.registers[hole as usize]).collect()
    }

    pub(super) fn fill(&mut self, stop: usize, words: &[Word]) {
        for (&hole, &word) in self.holes[stop].iter().zip(words) {
            self.registers[hole as usize] = word;
        }
    }

    /// Whether the store has to be cleaned up.
    pub(super) fn is_full(&self, store: &Store) -> bool {
        store.bytes_used() + self.young.kept >= self.most_bytes
    }

    /// Whether the young terms have filled the room that there is for them.
    pub(super) fn is_crowded(&self) -> bool {
        self.young.bytes >= self.most_young
    }

    fn has_to_pause(&self, store: &Store, passes: u32) -> bool {
        passes >= self.most_passes || self.is_crowded() || self.is_full(store)
    }

    /// Lets the terms in the holes of a stop grow up, and forgets all others. `integers` says which
    /// words aren't terms. If this isn't the last time, maps that change may stay as they are.
    pub(super) fn settle(
        &mut self,
        store: &mut Store,
        stop: usize,
        integers: &[bool],
        is_last: bool,
    ) {
        let holes = self.holes[stop].iter().zip(integers).filter(|&(_, integer)| !integer);
        let holes: Vec<usize> = holes.map(|(&hole, _)| hole as usize).collect();
        let mut words: Vec<Word> = holes.iter().map(|&hole| self.registers[hole]).collect();
        self.young.settle(store, &mut words, is_last);
        for (hole, word) in holes.into_iter().zip(words) {
            self.registers[hole] = word;
        }
    }

    /// How many instructions there are, those that aren't used any more included.
    pub(super) fn len(&self) -> usize {
        self.code.len()
    }

    /// Runs from a stop on. Gives the last stop that it has reached.
    pub(super) fn run(&mut self, store: &mut Store, stop: usize, left: &mut Left) -> (usize, Exit) {
        let (mut stop, mut pc) = (stop, self.starts[stop] as usize);
        let mut passes = 0;
        loop {
            let instruction = self.code[pc];
            pc += 1;
            let registers = &mut self.registers;
            // Where to go on if the answer to a question is no.
            let no = match instruction {
                Instruction::Compute { operation, a, b, to, otherwise } => {
                    let result = operation.compute(registers[a as usize], registers[b as usize]);
                    // Without a result, nobody reads this register.
                    registers[to as usize] = result.unwrap_or(0);
                    result.is_none().then_some(otherwise)
                }
                Instruction::Equal { a, b, otherwise } => {
                    (registers[a as usize] != registers[b as usize]).then_some(otherwise)
                }
                Instruction::Less { a, b, otherwise } => {
                    (registers[a as usize] >= registers[b as usize]).then_some(otherwise)
                }
                Instruction::Move { from, to } => {
                    registers[to as usize] = registers[from as usize];
                    None
                }
                Instruction::Take { steps, applied } if left.take(steps, applied) => None,
                Instruction::Take { .. } => return (stop, Exit::Limit),
                Instruction::Term { integer, to } => {
                    registers[to as usize] = integer_word(store, registers[integer as usize]);
                    None
                }
                Instruction::Go { stop } if self.has_to_pause(store, passes) => {
                    return (stop as usize, Exit::Pause);
                }
                Instruction::Go { stop: next } => {
                    stop = next as usize;
                    pc = self.later_starts[stop] as usize;
                    passes += 1;
                    None
                }
                Instruction::New => return (stop, Exit::New),
                _ => self.look(store, instruction),
            };
            if let Some(no) = no {
                pc = no as usize;
            }
        }
    }

    /// Runs an instruction that looks at terms. Gives the place to go on at if it is a question, and
    /// the answer is no.
    fn look(&mut self, store: &mut Store, instruction: Instruction) -> Option<Pc> {
        let Program { registers, young, .. } = self;
        let word = |register: Register| registers[register as usize];
        let (to, word) = match instruction {
            Instruction::Same { a, b, otherwise } => {
                return (!young.is_same(store, word(a), word(b))).then_some(otherwise);
            }
            Instruction::Symbol { term, symbol, otherwise } => {
                return (young.symbol(store, word(term)) != Some(symbol)).then_some(otherwise);
            }
            Instruction::IsInteger { term, otherwise } => {
                return to_integer(store, word(term)).is_none().then_some(otherwise);
            }
            Instruction::IsWide { term, otherwise } => {
                let term = young.grow(store, word(term));
                let is_wide = matches!(store.view(term), View::Int(Int::Big(_)));
                return (!is_wide).then_some(otherwise);
            }
            Instruction::Has { map, key, to, otherwise } => {
                match young.get(store, word(map), word(key)) {
                    Some(value) => (to, value),
                    None => return Some(otherwise),
                }
            }
            Instruction::Argument { term, place, to } => {
                (to, young.argument(store, word(term), place))
            }
            Instruction::Integer { term, to } => {
                (to, to_integer(store, word(term)).expect("it was checked to be an integer"))
            }
            Instruction::Size { of, to } => (to, young.size(store, word(of))),
            Instruction::Item { list, place, to } => (to, young.item(store, word(list), place)),
            _ => return self.build(store, instruction),
        };
        self.registers[to as usize] = word;
        None
    }

    /// Runs an instruction that makes a new term. It gives the same as `look`.
    fn build(&mut self, store: &mut Store, instruction: Instruction) -> Option<Pc> {
        let Program { registers, young, arguments: all, .. } = self;
        let word = |register: Register| registers[register as usize];
        let words = |(start, end)| all[start as usize..end as usize].iter().map(|&from| word(from));
        let (to, word) = match instruction {
            Instruction::Put { map, key, value, to } => {
                (to, young.put(store, word(map), word(key), word(value)))
            }
            Instruction::Remove { map, key, to } => (to, young.remove(store, word(map), word(key))),
            Instruction::Range { list, front, back, to } => {
                (to, young.range(store, word(list), [front, back]))
            }
            Instruction::Build { symbol, arguments, to } => {
                (to, young.app(symbol, words(arguments)))
            }
            Instruction::Join { sort, arguments, middle, to } => {
                (to, young.join(store, sort, words(arguments), middle))
            }
            Instruction::Call { run, arguments, sort, width, to, otherwise } => {
                let args: Vec<TermId> =
                    words(arguments).map(|word| young.grow(store, word)).collect();
                match run(&mut Call { store, args: &args, sort, width, names: &[] }) {
                    Ok(result) => (to, to_word(store, result)),
                    Err(_) => return Some(otherwise),
                }
            }
            _ => unreachable!("all others are handled before"),
        };
        self.registers[to as usize] = word;
        None
    }
}

/// Cleaning up.
impl Program {
    /// Shows each term that the code uses, so that it can be replaced.
    pub(super) fn visit(&mut self, change: &mut dyn FnMut(&mut TermId)) {
        // The registers say in which order they come, both times.
        let mut terms: Vec<(Register, TermId)> =
            self.terms.drain().map(|(term, register)| (register, term)).collect();
        terms.sort_unstable();
        for (register, mut term) in terms {
            change(&mut term);
            self.terms.insert(term, register);
        }
    }

    /// Puts all terms that the code uses into their registers.
    pub(super) fn fill_terms(&mut self, store: &Store) {
        for (&term, &register) in &self.terms {
            self.registers[register as usize] = to_word(store, term);
        }
    }
}

impl Path {
    /// Shows each term in it, so that it can be replaced.
    pub(super) fn visit(&mut self, change: &mut dyn FnMut(&mut TermId)) {
        let asked = self.checks.iter_mut().flat_map(|check| check.question.needs_mut());
        visit(asked.chain(&mut self.holes), change);
    }
}

/// Shows each term among some operands, so that it can be replaced.
pub(super) fn visit<'o>(
    operands: impl Iterator<Item = &'o mut Operand>,
    change: &mut dyn FnMut(&mut TermId),
) {
    for operand in operands {
        if let Operand::KnownTerm(term) = operand {
            change(term);
        }
    }
}

/// Writing the code.
impl Program {
    /// Writes the code of a stop again, after it got another way.
    pub(super) fn compile(&mut self, store: &Store, number: usize, stop: &Stopover) {
        self.starts[number] = self.write(number, stop, &Facts::new());
        self.fill_terms(store);
        // The facts may not hold any more after the new way.
        self.later_starts.clone_from(&self.starts);
    }

    /// Writes the code of all stops again, and also code that relies on their facts.
    pub(super) fn compile_all(&mut self, store: &Store, stops: &[Stopover], facts: &[Facts]) {
        self.code.truncate(1);
        self.arguments.clear();
        for (number, (stop, facts)) in stops.iter().zip(facts).enumerate() {
            if !stop.paths.is_empty() {
                self.starts[number] = self.write(number, stop, &Facts::new());
                self.later_starts[number] = self.write(number, stop, facts);
            }
        }
        self.fill_terms(store);
    }

    /// Writes the code for all the ways that go on from a stop. Runs that start there ask the same
    /// questions until one has another answer, so the ways make a tree. Gives the start of the code.
    fn write(&mut self, stop: usize, own: &Stopover, facts: &Facts) -> Pc {
        let (start, origins) = (self.end(), &own.origins[..]);
        let mut open = vec![Branch {
            from: None,
            paths: own.paths.iter().collect(),
            asked: 0,
            done: Done::default(),
        }];
        while let Some(mut branch) = open.pop() {
            self.continue_at_end(branch.from);
            while let Some(question) = branch.next_question(facts) {
                self.question(stop, origins, question, &mut branch.done);
                open.extend(self.divide(&mut branch));
            }
            match branch.paths.first() {
                Some(path) => self.finish(stop, origins, path, &mut branch.done),
                None => self.code.push(Instruction::New),
            }
        }
        start
    }

    /// Goes on with the ways that have the answer yes to the question that was just written. Gives
    /// the others, unless they are all that there is. Then it goes on with those.
    fn divide<'p>(&mut self, branch: &mut Branch<'p>) -> Option<Branch<'p>> {
        let from = Some(self.code.len() - 1);
        let is_yes = |path: &&Path| path.checks[branch.asked].answer;
        let (yes, no): (Vec<&Path>, Vec<&Path>) =
            branch.paths.iter().partition(|path| is_yes(path));
        branch.asked += 1;
        if yes.is_empty() {
            self.code.push(Instruction::New);
            self.continue_at_end(from);
            branch.paths = no;
            return None;
        }
        branch.paths = yes;
        let done = branch.done.clone();
        (!no.is_empty()).then_some(Branch { from, paths: no, asked: branch.asked, done })
    }

    /// Lets a question with the answer no go on at the end of the code.
    fn continue_at_end(&mut self, question: Option<usize>) {
        let end = self.end();
        match question.map(|question| &mut self.code[question]) {
            Some(
                Instruction::Equal { otherwise, .. }
                | Instruction::Same { otherwise, .. }
                | Instruction::Less { otherwise, .. }
                | Instruction::Symbol { otherwise, .. }
                | Instruction::Has { otherwise, .. }
                | Instruction::IsInteger { otherwise, .. }
                | Instruction::IsWide { otherwise, .. }
                | Instruction::Call { otherwise, .. }
                | Instruction::Compute { otherwise, .. },
            ) => *otherwise = end,
            Some(_) => unreachable!("only questions have two answers"),
            None => {}
        }
    }

    /// Asks a question. Until there is another way, the answer no leads to the end of what is known.
    fn question(&mut self, stop: usize, origins: &[Origin], question: Question, done: &mut Done) {
        let mut place = |operand| self.place(stop, origins, operand, done);
        let instruction = match question {
            Question::Equal(a, b) => {
                Instruction::Equal { a: place(a), b: place(b), otherwise: NEW }
            }
            Question::Same(a, b) => Instruction::Same { a: place(a), b: place(b), otherwise: NEW },
            Question::Less(a, b) => Instruction::Less { a: place(a), b: place(b), otherwise: NEW },
            Question::Symbol(term, symbol) => {
                Instruction::Symbol { term: place(term), symbol, otherwise: NEW }
            }
            Question::Has(map, key) => {
                let (map_at, key_at) = (place(map), place(key));
                let to = self.spare(done);
                // Whoever has found a key takes its value next.
                let value = Origin::Got([map, key]);
                if let Some(value) = origins.iter().position(|origin| *origin == value) {
                    let value = u32::try_from(value).expect("a recording is short");
                    done.places.insert(value, to);
                }
                Instruction::Has { map: map_at, key: key_at, to, otherwise: NEW }
            }
            Question::Wide(term) => Instruction::IsWide { term: place(term), otherwise: NEW },
            Question::Fits(value) => {
                let Operand::Value(value) = value else { unreachable!("it is computed") };
                // Computing it answers the question.
                return self.compute(stop, origins, value, done);
            }
            Question::Integer(term) => Instruction::IsInteger { term: place(term), otherwise: NEW },
        };
        self.code.push(instruction);
    }

    /// The register of a value. If it isn't computed yet, that comes first.
    fn place(
        &mut self,
        stop: usize,
        origins: &[Origin],
        operand: Operand,
        done: &mut Done,
    ) -> Register {
        let mut open = vec![operand];
        while let Some(&next) = open.last() {
            let missing = match next {
                Operand::Value(value) if self.find(stop, origins, next, done).is_none() => {
                    let needs = origins[value as usize].needs().iter().copied();
                    needs.filter(|&part| self.find(stop, origins, part, done).is_none()).collect()
                }
                _ => {
                    open.pop();
                    continue;
                }
            };
            let missing: Vec<Operand> = missing;
            if let (true, Operand::Value(value)) = (missing.is_empty(), next) {
                self.compute(stop, origins, value, done);
                open.pop();
            }
            open.extend(missing);
        }
        self.find(stop, origins, operand, done).expect("it was computed")
    }

    /// Writes the instruction that computes a value from others in registers.
    fn compute(&mut self, stop: usize, origins: &[Origin], value: u32, done: &mut Done) {
        let origin = &origins[value as usize];
        let needs = origin.needs().iter().map(|&part| self.place(stop, origins, part, done));
        let needs: Vec<Register> = needs.collect();
        let to = self.spare(done);
        let instruction = match *origin {
            Origin::Hole => unreachable!("a hole has its register from the start"),
            Origin::Computed(operation, _) => {
                Instruction::Compute { operation, a: needs[0], b: needs[1], to, otherwise: NEW }
            }
            Origin::Called(Called { hook, sort, width }, _) => {
                let run = ferrule_builtins::find(hook).expect("it was called before").run;
                let arguments = self.arguments(needs);
                Instruction::Call { run, arguments, sort, width, to, otherwise: NEW }
            }
            Origin::Argument(_, place) => Instruction::Argument { term: needs[0], place, to },
            Origin::Integer(_) => Instruction::Integer { term: needs[0], to },
            Origin::Term(_) => Instruction::Term { integer: needs[0], to },
            Origin::Built(symbol, _) => {
                Instruction::Build { symbol, arguments: self.arguments(needs), to }
            }
            // If nobody had to ask, it is a fact that the map has this key.
            Origin::Got(_) => Instruction::Has { map: needs[0], key: needs[1], to, otherwise: NEW },
            Origin::Put(_) => {
                Instruction::Put { map: needs[0], key: needs[1], value: needs[2], to }
            }
            Origin::Taken(_) => Instruction::Remove { map: needs[0], key: needs[1], to },
            Origin::Size(_) => Instruction::Size { of: needs[0], to },
            Origin::Item(_, place) => Instruction::Item { list: needs[0], place, to },
            Origin::Range(_, front, back) => Instruction::Range { list: needs[0], front, back, to },
            Origin::Joined { sort, middle, .. } => {
                let middle = middle.map_or(0, |at| u32::try_from(at).expect("a rule is short"));
                Instruction::Join { sort, arguments: self.arguments(needs), middle, to }
            }
        };
        self.code.push(instruction);
        done.places.insert(value, to);
    }

    fn find(
        &mut self,
        stop: usize,
        origins: &[Origin],
        operand: Operand,
        done: &Done,
    ) -> Option<Register> {
        let (found, value) = match operand {
            Operand::Value(value) if origins[value as usize] == Origin::Hole => {
                return Some(self.holes[stop][value as usize]);
            }
            Operand::Value(value) => return done.places.get(&value).copied(),
            Operand::Known(value) => (self.integers.get(&value), value),
            // It gets into its register when all code is written.
            Operand::KnownTerm(term) => (self.terms.get(&term), 0),
        };
        if let Some(&register) = found {
            return Some(register);
        }
        let register = self.register(value);
        match operand {
            Operand::KnownTerm(term) => self.terms.insert(term, register),
            _ => self.integers.insert(value, register),
        };
        Some(register)
    }

    /// Lists registers. Gives where the list starts and ends.
    fn arguments(&mut self, registers: Vec<Register>) -> (u32, u32) {
        let length = |list: &Vec<Register>| u32::try_from(list.len()).expect("the code is limited");
        let start = length(&self.arguments);
        self.arguments.extend(registers);
        (start, length(&self.arguments))
    }

    fn spare(&mut self, done: &mut Done) -> Register {
        if done.spares == self.spares.len() {
            let register = self.register(0);
            self.spares.push(register);
        }
        done.spares += 1;
        self.spares[done.spares - 1]
    }

    /// Fills the holes of the next stop, and goes there.
    fn finish(&mut self, stop: usize, origins: &[Origin], path: &Path, done: &mut Done) {
        let mut moves = Vec::new();
        for (at, &hole) in path.holes.iter().enumerate() {
            let (from, to) = (self.place(stop, origins, hole, done), self.holes[path.to][at]);
            if from != to {
                moves.push((from, to));
            }
        }
        self.code.push(Instruction::Take { steps: path.steps, applied: path.applied });
        // A register is written when no other move has to read it any more.
        while !moves.is_empty() {
            let free = |&(_, to): &(Register, Register)| moves.iter().all(|&(from, _)| from != to);
            if let Some(at) = moves.iter().position(free) {
                let (from, to) = moves.swap_remove(at);
                self.code.push(Instruction::Move { from, to });
                continue;
            }
            // The rest goes round in circles, so one value has to wait somewhere else.
            let (waiting, to) = (moves[0].1, self.spare(done));
            self.code.push(Instruction::Move { from: waiting, to });
            for (from, _) in moves.iter_mut().filter(|(from, _)| *from == waiting) {
                *from = to;
            }
        }
        let stop = u32::try_from(path.to).expect("the stops are limited");
        self.code.push(Instruction::Go { stop });
    }
}

/// Ways whose code is still to be written, after the question at `from` was answered with no.
struct Branch<'p> {
    from: Option<usize>,
    paths: Vec<&'p Path>,
    asked: usize,
    done: Done,
}

impl Branch<'_> {
    /// The next question that the facts don't answer. All ways here ask the same one.
    fn next_question(&mut self, facts: &Facts) -> Option<Question> {
        loop {
            let question = self.paths.first()?.checks.get(self.asked)?.question;
            let Some(&answer) = facts.get(&question) else { return Some(question) };
            self.paths.retain(|path| path.checks[self.asked].answer == answer);
            self.asked += 1;
        }
    }
}

/// The registers of the values that are computed already, and how many spare ones they use.
#[derive(Clone, Default)]
struct Done {
    places: HashMap<u32, Register>,
    spares: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stopover(origins: &[Origin], paths: Vec<Path>) -> Stopover {
        // The code doesn't look at the shape and its holes.
        Stopover { shape: TermId(0), holes: Vec::new(), origins: origins.to_vec(), paths }
    }

    /// Ways that swap two integers and add to a third one, until it is 5.
    #[test]
    fn integers_change_places() {
        let [a, b, count] = [0, 1, 2].map(Operand::Value);
        let (mut program, store) = (Program::default(), &mut Store::new());
        let stop = program.add_stop(None, &[a, b, count]);
        let sum = |by| Origin::Computed(Operation::Add, [count, Operand::Known(by)]);
        let origins = [Origin::Hole, Origin::Hole, Origin::Hole, sum(1), sum(100), sum(i64::MAX)];
        let path = |answer, sum| Path {
            checks: vec![Check { question: Question::Less(count, Operand::Known(5)), answer }],
            to: stop,
            holes: vec![b, a, Operand::Value(sum)],
            steps: 10,
            applied: 12,
        };
        program.compile(store, stop, &stopover(&origins, vec![path(true, 3)]));
        program.fill(stop, &[7, 8, 0]);
        let mut left = Left { steps: 1000, applied: 1000 };
        assert_eq!(program.run(store, stop, &mut left), (stop, Exit::New));
        assert_eq!((program.holes(stop), left.steps, left.applied), (vec![8, 7, 5], 950, 940));

        program.compile(store, stop, &stopover(&origins, vec![path(true, 3), path(false, 4)]));
        assert_eq!(program.run(store, stop, &mut left), (stop, Exit::Limit));
        assert_eq!((program.holes(stop), left.applied), (vec![8, 7, 7805], 4));

        program.compile(store, stop, &stopover(&origins, vec![path(false, 5)]));
        left = Left { steps: 1000, applied: 1000 };
        assert_eq!(program.run(store, stop, &mut left), (stop, Exit::New));
        assert_eq!(program.holes(stop), [8, 7, 7805]);
        program.fill(stop, &[7, 8, 0]);
        assert_eq!(program.run(store, stop, &mut left), (stop, Exit::New));
    }

    /// 12 is divided by 3 again and again. There is no way on once somebody divides by 0.
    #[test]
    fn a_call_without_a_result_ends_the_way() {
        let (mut program, store) = (Program::default(), &mut Store::new());
        let [zero, three, twelve] = [0, 3, 12].map(|value| store.small_int(value));
        let [divisor, result] = [0, 1].map(Operand::Value);
        let called = Called { hook: "INT.tdiv", sort: SortId(0), width: 0 };
        let origins =
            [Origin::Hole, Origin::Called(called, vec![Operand::KnownTerm(twelve), divisor])];
        let stop = program.add_stop(None, &[divisor]);
        let path = Path {
            checks: vec![Check { question: Question::Fits(result), answer: true }],
            to: stop,
            holes: vec![result],
            steps: 1,
            applied: 1,
        };
        program.compile(store, stop, &stopover(&origins, vec![path]));
        let mut left = Left { steps: 3, applied: 3 };
        program.fill(stop, &[to_word(store, three)]);
        assert_eq!(program.run(store, stop, &mut left), (stop, Exit::Limit));
        // 12 / 3 is 4, 12 / 4 is 3, and then it is 4 again.
        let four = store.small_int(4);
        assert_eq!(program.holes(stop), [to_word(store, four)]);

        program.fill(stop, &[to_word(store, zero)]);
        left = Left { steps: 3, applied: 3 };
        assert_eq!(program.run(store, stop, &mut left), (stop, Exit::New));
        assert_eq!((program.holes(stop), left.steps), (vec![to_word(store, zero)], 3));
    }
}
