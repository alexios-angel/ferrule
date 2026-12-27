//! Recordings as code that works on integers, and builds terms only where a stop needs them.

use super::collections::{collection, item, join, range, size};
use super::record::{Called, Check, Operand, Operation, Origin, Question};
use ferrule_builtins::{Call, Outcome};
use ferrule_term::{Int, SortId, Store, SymbolId, TermId, View};
use std::collections::{HashMap, HashSet};

type Register = u32;
type Pc = u32;

/// A register holds an integer, or the number of a term.
type Word = i64;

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
        memo: u32,
    },
    /// Builds a term. Its arguments are listed apart.
    Build {
        symbol: SymbolId,
        arguments: (u32, u32),
        to: Register,
        memo: u32,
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
        memo: u32,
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
    /// Goes on at another stop. `builds` says that there are new terms, which need room.
    Go {
        stop: u32,
        builds: bool,
    },
    /// Nobody has come this way yet.
    New,
}

impl Instruction {
    /// Whether it may add terms to the store.
    fn builds(&self) -> bool {
        matches!(
            self,
            Instruction::Term { .. }
                | Instruction::Call { .. }
                | Instruction::Build { .. }
                | Instruction::Join { .. }
                | Instruction::Put { .. }
                | Instruction::Remove { .. }
                | Instruction::Range { .. }
        )
    }
}

/// What an instruction has built the last time. Each term is there only once, so if the parts are the
/// same again, the result is as well.
#[derive(Clone, Copy)]
struct Memo {
    parts: [Word; 3],
    result: Word,
}

impl Memo {
    /// Nothing was built yet. No term has this number.
    const NOTHING: Memo = Memo { parts: [0; 3], result: -1 };

    fn get(&mut self, parts: [Word; 3], build: impl FnOnce() -> TermId) -> Word {
        if self.result < 0 || self.parts != parts {
            *self = Memo { parts, result: to_word(build()) };
        }
        self.result
    }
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

/// The word for a term.
pub(super) fn to_word(term: TermId) -> Word {
    term.0.into()
}

pub(super) fn to_term(word: Word) -> TermId {
    TermId(u32::try_from(word).expect("only the word of a term is read as one"))
}

/// The place in the code that nobody has come to yet.
const NEW: Pc = 0;

/// The code for all stops, and the registers that they share.
pub(super) struct Program {
    code: Vec<Instruction>,
    /// Where the code of each stop starts.
    starts: Vec<Pc>,
    /// The register of each hole.
    holes: Vec<Vec<Register>>,
    registers: Vec<i64>,
    integers: HashMap<i64, Register>,
    terms: HashMap<TermId, Register>,
    /// The registers that `Build` takes its arguments from, and what was in them the last time.
    arguments: Vec<Register>,
    last: Vec<Word>,
    memos: Vec<Memo>,
    /// The parts of the term that is built, kept to use the same memory again.
    parts: Vec<TermId>,
    /// Registers for what is only needed until the next stop.
    spares: Vec<Register>,
    /// The code stops for a cleanup when the store has this many bytes.
    pub(super) most_bytes: usize,
}

/// So many stops are passed before somebody looks at the clock.
const PASSES: u32 = 1 << 12;

impl Default for Program {
    fn default() -> Program {
        Program {
            code: vec![Instruction::New],
            starts: Vec::new(),
            holes: Vec::new(),
            registers: Vec::new(),
            integers: HashMap::new(),
            terms: HashMap::new(),
            arguments: Vec::new(),
            last: Vec::new(),
            memos: Vec::new(),
            parts: Vec::new(),
            spares: Vec::new(),
            most_bytes: usize::MAX,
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
                Instruction::Go { stop: next, builds }
                    if passes == PASSES || (builds && store.bytes_used() >= self.most_bytes) =>
                {
                    return (next as usize, Exit::Pause);
                }
                Instruction::Go { stop: next, .. } => {
                    stop = next as usize;
                    pc = self.starts[stop] as usize;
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

    fn term(&self, register: Register) -> TermId {
        to_term(self.registers[register as usize])
    }

    /// Runs an instruction that looks at terms. Gives the place to go on at if it is a question, and
    /// the answer is no.
    fn look(&mut self, store: &mut Store, instruction: Instruction) -> Option<Pc> {
        let (to, word) = match instruction {
            Instruction::Symbol { term, symbol, otherwise } => {
                let term = store.view(self.term(term));
                let is_same = matches!(term, View::App { symbol: own, .. } if own == symbol);
                return (!is_same).then_some(otherwise);
            }
            Instruction::IsInteger { term, otherwise } => {
                let is_small = matches!(store.view(self.term(term)), View::Int(Int::Small(_)));
                return (!is_small).then_some(otherwise);
            }
            Instruction::IsWide { term, otherwise } => {
                let is_wide = matches!(store.view(self.term(term)), View::Int(Int::Big(_)));
                return (!is_wide).then_some(otherwise);
            }
            Instruction::Has { map, key, to, otherwise } => {
                match store.get(collection(store, self.term(map)), self.term(key)) {
                    Some(value) => (to, to_word(value)),
                    None => return Some(otherwise),
                }
            }
            Instruction::Argument { term, place, to } => match store.view(self.term(term)) {
                View::App { args, .. } => (to, to_word(args[place as usize])),
                _ => unreachable!("its symbol was checked"),
            },
            Instruction::Integer { term, to } => match store.view(self.term(term)) {
                View::Int(Int::Small(value)) => (to, value),
                _ => unreachable!("it was checked to be an integer"),
            },
            Instruction::Size { of, to } => (to, size(store, self.term(of))),
            Instruction::Item { list, place, to } => {
                (to, to_word(item(store, self.term(list), place)))
            }
            _ => return self.build(store, instruction),
        };
        self.registers[to as usize] = word;
        None
    }

    /// Runs an instruction that may make a new term. It gives the same as `look`.
    fn build(&mut self, store: &mut Store, instruction: Instruction) -> Option<Pc> {
        let (to, word) = match instruction {
            Instruction::Term { integer, to, memo } => {
                let value = self.registers[integer as usize];
                let memo = &mut self.memos[memo as usize];
                (to, memo.get([value, 0, 0], || store.small_int(value)))
            }
            Instruction::Put { map, key, value, to, memo } => {
                let parts = [map, key, value].map(|it| self.registers[it as usize]);
                let built = self.memos[memo as usize].get(parts, || {
                    let [map, key, value] = parts.map(to_term);
                    store.insert_entry(collection(store, map), key, value)
                });
                (to, built)
            }
            Instruction::Remove { map, key, to } => {
                let map = collection(store, self.term(map));
                (to, to_word(store.remove_entry(map, self.term(key))))
            }
            Instruction::Range { list, front, back, to } => {
                (to, to_word(range(store, self.term(list), front, back)))
            }
            Instruction::Build { symbol, arguments, to, memo } => {
                (to, self.apply(store, symbol, arguments, memo))
            }
            Instruction::Join { sort, arguments, middle, to } => {
                self.collect(arguments);
                (to, to_word(join(store, sort, &self.parts, middle as usize)))
            }
            Instruction::Call { run, arguments, sort, width, to, otherwise } => {
                self.collect(arguments);
                match run(&mut Call { store, args: &self.parts, sort, width, names: &[] }) {
                    Ok(result) => (to, to_word(result)),
                    Err(_) => return Some(otherwise),
                }
            }
            _ => unreachable!("all others are handled before"),
        };
        self.registers[to as usize] = word;
        None
    }

    /// Puts the terms of some arguments into `parts`.
    fn collect(&mut self, (start, end): (u32, u32)) {
        let from = &self.arguments[start as usize..end as usize];
        self.parts.clear();
        self.parts.extend(from.iter().map(|&from| to_term(self.registers[from as usize])));
    }

    /// Applies a symbol, unless its arguments are those of the last time.
    fn apply(
        &mut self,
        store: &mut Store,
        symbol: SymbolId,
        (start, end): (u32, u32),
        memo: u32,
    ) -> Word {
        let from = &self.arguments[start as usize..end as usize];
        let last = &mut self.last[start as usize..end as usize];
        let memo = &mut self.memos[memo as usize];
        let mut is_same = memo.result >= 0;
        for (&from, last) in from.iter().zip(&mut *last) {
            let word = self.registers[from as usize];
            is_same &= *last == word;
            *last = word;
        }
        if !is_same {
            self.parts.clear();
            self.parts.extend(last.iter().map(|&word| to_term(word)));
            memo.result = to_word(store.app(symbol, &self.parts));
        }
        memo.result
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
            self.registers[register as usize] = to_word(term);
            self.terms.insert(term, register);
        }
        self.memos.fill(Memo::NOTHING);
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
    /// Writes the code of a stop again, for all the ways that go on from there. Runs that start
    /// there ask the same questions until one has another answer, so the ways make a tree.
    pub(super) fn compile(&mut self, stop: usize, origins: &[Origin], paths: &[Path]) {
        self.starts[stop] = self.end();
        let mut open = vec![Branch {
            from: None,
            paths: paths.iter().collect(),
            asked: 0,
            done: Done::default(),
        }];
        while let Some(mut branch) = open.pop() {
            self.continue_at_end(branch.from);
            while let Some(check) = branch.paths[0].checks.get(branch.asked) {
                self.question(stop, origins, check.question, &mut branch.done);
                open.extend(self.divide(&mut branch));
            }
            self.finish(stop, origins, branch.paths[0], &mut branch.done);
        }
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
            Question::Equal(a, b) | Question::Same(a, b) => {
                Instruction::Equal { a: place(a), b: place(b), otherwise: NEW }
            }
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
            Origin::Term(_) => Instruction::Term { integer: needs[0], to, memo: self.memo() },
            Origin::Built(symbol, _) => {
                let memo = self.memo();
                Instruction::Build { symbol, arguments: self.arguments(needs), to, memo }
            }
            Origin::Got(_) => unreachable!("it is there since the key was found"),
            Origin::Put(_) => {
                let memo = self.memo();
                Instruction::Put { map: needs[0], key: needs[1], value: needs[2], to, memo }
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
        let (found, word) = match operand {
            Operand::Value(value) if origins[value as usize] == Origin::Hole => {
                return Some(self.holes[stop][value as usize]);
            }
            Operand::Value(value) => return done.places.get(&value).copied(),
            Operand::Known(value) => (self.integers.get(&value), value),
            Operand::KnownTerm(term) => (self.terms.get(&term), to_word(term)),
        };
        if let Some(&register) = found {
            return Some(register);
        }
        let register = self.register(word);
        match operand {
            Operand::KnownTerm(term) => self.terms.insert(term, register),
            _ => self.integers.insert(word, register),
        };
        Some(register)
    }

    /// Lists registers. Gives where the list starts and ends.
    fn arguments(&mut self, registers: Vec<Register>) -> (u32, u32) {
        let length = |list: &Vec<Register>| u32::try_from(list.len()).expect("the code is limited");
        let start = length(&self.arguments);
        self.arguments.extend(registers);
        self.last.resize(self.arguments.len(), 0);
        (start, length(&self.arguments))
    }

    fn memo(&mut self) -> u32 {
        self.memos.push(Memo::NOTHING);
        u32::try_from(self.memos.len() - 1).expect("the code is limited")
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
        let start = self.starts[stop] as usize;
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
        let builds = self.code[start..].iter().any(Instruction::builds);
        self.code.push(Instruction::Go { stop, builds });
    }
}

/// Ways whose code is still to be written, after the question at `from` was answered with no.
struct Branch<'p> {
    from: Option<usize>,
    paths: Vec<&'p Path>,
    asked: usize,
    done: Done,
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
        program.compile(stop, &origins, &[path(true, 3)]);
        program.fill(stop, &[7, 8, 0]);
        let mut left = Left { steps: 1000, applied: 1000 };
        assert_eq!(program.run(store, stop, &mut left), (stop, Exit::New));
        assert_eq!((program.holes(stop), left.steps, left.applied), (vec![8, 7, 5], 950, 940));

        program.compile(stop, &origins, &[path(true, 3), path(false, 4)]);
        assert_eq!(program.run(store, stop, &mut left), (stop, Exit::Limit));
        assert_eq!((program.holes(stop), left.applied), (vec![8, 7, 7805], 4));

        program.compile(stop, &origins, &[path(false, 5)]);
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
        program.compile(stop, &origins, &[path]);
        let mut left = Left { steps: 3, applied: 3 };
        program.fill(stop, &[to_word(three)]);
        assert_eq!(program.run(store, stop, &mut left), (stop, Exit::Limit));
        // 12 / 3 is 4, 12 / 4 is 3, and then it is 4 again.
        let four = store.small_int(4);
        assert_eq!(program.holes(stop), [to_word(four)]);

        program.fill(stop, &[to_word(zero)]);
        left = Left { steps: 3, applied: 3 };
        assert_eq!(program.run(store, stop, &mut left), (stop, Exit::New));
        assert_eq!((program.holes(stop), left.steps), (vec![to_word(zero)], 3));
    }
}
