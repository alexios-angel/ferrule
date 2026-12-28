//! Recordings as code that works on integers, and builds terms only where a stop needs them.

use super::values::{Constant, Operand, Operation};
use super::words::{Word, constant, integer_word, to_integer, to_word};
use super::young::Young;
use crate::run::Left;
use ferrule_builtins::{Call, Outcome};
use ferrule_term::{SortId, Store, SymbolId, TermId};
use hashbrown::{HashMap, HashSet};

mod write;

type Register = u32;
type Pc = u32;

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
    /// Whether a term is a constant of this kind.
    Is {
        term: Register,
        kind: Constant,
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
            Instruction::Is { term, kind, otherwise } => {
                return (constant(store, word(term)) != Some(kind)).then_some(otherwise);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::stops::{Path, Stopover};
    use crate::replay::values::{Called, Check, Origin, Question};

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
