//! Writing the code of the stops.

use super::{Instruction, NEW, Pc, Program, Register};
use crate::replay::facts::Facts;
use crate::replay::stops::{Path, Stopover};
use crate::replay::values::{Called, Operand, Origin, Question};
use ferrule_term::Store;
use hashbrown::HashMap;

impl Program {
    /// Writes the code of a stop again, after it got another way.
    pub(in crate::replay) fn compile(&mut self, store: &Store, number: usize, stop: &Stopover) {
        self.starts[number] = self.write(number, stop, &Facts::new());
        self.fill_terms(store);
        // The facts may not hold any more after the new way.
        self.later_starts.clone_from(&self.starts);
    }

    /// Writes the code of all stops again, and also code that relies on their facts.
    pub(in crate::replay) fn compile_all(
        &mut self,
        store: &Store,
        stops: &[Stopover],
        facts: &[Facts],
    ) {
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
                | Instruction::Is { otherwise, .. }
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
            Question::Is(term, kind) => Instruction::Is { term: place(term), kind, otherwise: NEW },
            Question::Fits(value) => {
                let Operand::Value(value) = value else { unreachable!("it is computed") };
                // Computing it answers the question.
                return self.compute(stop, origins, value, done);
            }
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
