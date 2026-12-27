//! Questions about one program, for every input.

use crate::explore::Side;
use crate::hooks::handle;
use crate::memory::Chunk;
use crate::question::{GaveUp, Possible, Question};
use crate::rules::Rules;
use crate::run::{Call, End, MEMORY, MOST_CALLS};
use crate::show::Printer;
use crate::state::State;
use crate::value::ValueId;
use ferrule_engine::{Engine, Interrupted, Limits};
use ferrule_term::{Store, TermId};
use num_bigint::BigUint;
use std::collections::BTreeMap;
use std::path::Path;

/// How questions are answered.
#[derive(Clone, Copy)]
pub struct Options<'a> {
    /// The Z3 to ask.
    pub solver: &'a Path,
    /// What a question may use.
    pub limits: Limits,
    /// A folder that gets a file for each question to Z3, for others to check.
    pub save_queries: Option<&'a Path>,
}

/// A program whose input isn't known.
pub struct Asked<'a> {
    /// The definition of its language.
    pub engine: &'a Engine,
    /// The store that has the program. The terms of an answer go there as well.
    pub store: Store,
    /// The program.
    pub program: TermId,
    /// How its questions are answered.
    pub options: Options<'a>,
    /// The simplification rules that the last answer relies on without a proof, by file and line.
    pub trusted: Vec<String>,
}

/// Whether the result of a program is always true, which means any number but 0.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Always {
    /// It is, for every input for which the program has a result.
    Yes,
    /// It isn't for this input. The program was run on it.
    No(TermId),
}

/// What a program does for some of its inputs.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Case {
    /// When it does that.
    pub when: String,
    /// How it ends, such as `returned(a0 + 1)`.
    pub end: String,
    /// The calls that it makes, the first one first. `r0` is what the first one gives.
    pub calls: Vec<String>,
    /// What it leaves in registers and memory, by the place. After a call, this has only what was
    /// written since then.
    pub writes: BTreeMap<String, String>,
}

impl Asked<'_> {
    fn with<T>(
        &mut self,
        interrupted: Interrupted,
        ask: impl FnOnce(&mut Question, &mut Side, TermId) -> Result<T, GaveUp>,
    ) -> Result<T, GaveUp> {
        self.trusted.clear();
        let rules = Rules::new(self.engine.definition())?;
        let mut question = Question::new(&self.options, rules, interrupted);
        let mut side = Side { engine: self.engine, store: std::mem::take(&mut self.store) };
        let answer = ask(&mut question, &mut side, self.program);
        let proved = question.prove_rules(&mut side.store);
        self.store = side.store;
        self.trusted = question.context.rules.trusted();
        answer.and_then(|answer| proved.map(|()| answer))
    }

    /// Whether the program returns something other than 0 for every input.
    pub fn always(&mut self, interrupted: Interrupted) -> Result<Always, GaveUp> {
        self.with(interrupted, |question, side, program| {
            let mut unsure = None;
            for (state, value) in question.results(side, program)? {
                match question.zero(side, program, (&state, value)) {
                    Ok(None) => {}
                    Ok(Some(input)) => return Ok(Always::No(input)),
                    // Another way to go can still have an input that settles it.
                    Err(why) => unsure = Some(why),
                }
            }
            unsure.map_or(Ok(Always::Yes), Err)
        })
    }

    /// Every value that the program can return, with an input for each. Gives up if there are more
    /// than `most`.
    pub fn values(
        &mut self,
        most: usize,
        interrupted: Interrupted,
    ) -> Result<BTreeMap<BigUint, TermId>, GaveUp> {
        self.with(interrupted, |question, side, program| {
            let results = question.results(side, program)?;
            let found = question.all_numbers(&results, most)?;
            let confirm = |(number, index)| {
                let input = question.confirm(side, program, (&number, index))?;
                Ok((number, input))
            };
            found.into_iter().map(confirm).collect()
        })
    }

    /// What the program does, as one case for each way that it can end.
    pub fn summarize(&mut self, interrupted: Interrupted) -> Result<Vec<Case>, GaveUp> {
        self.with(interrupted, |question, side, program| {
            let start = question.begin(side, program)?;
            let mut cases = Vec::new();
            for state in question.explore(side, vec![start])? {
                cases.extend(question.case(side, &state)?);
            }
            cases.sort_by(|a, b| (&a.when, &a.end).cmp(&(&b.when, &b.end)));
            Ok(cases)
        })
    }
}

impl Question<'_> {
    /// The first configuration of a program when nothing about its input is known.
    pub(crate) fn begin(&mut self, side: &mut Side, program: TermId) -> Result<State, GaveUp> {
        let arguments = self.arguments(&mut [(side, program)])?;
        self.start(side, program, &arguments)
    }

    /// Whether any input can get to this state.
    pub fn is_possible(&mut self, state: &State) -> Result<bool, GaveUp> {
        match self.possible(&state.path, &state.witnesses) {
            Possible::No => Ok(false),
            Possible::Yes(_) => Ok(true),
            Possible::Maybe(why) => Err(why),
        }
    }

    /// Runs a program in every way that returns a value. Gives up if some input ends in another
    /// way, unless that is undefined.
    fn results(
        &mut self,
        side: &mut Side,
        program: TermId,
    ) -> Result<Vec<(State, ValueId)>, GaveUp> {
        let start = self.begin(side, program)?;
        let mut results = Vec::new();
        for state in self.explore(side, vec![start])? {
            let reason = match self.end(side, state.term) {
                End::Returned(Some(value)) => {
                    results.push((state, value));
                    continue;
                }
                End::Undefined(_) => continue,
                End::Returned(None) => "the program returns no value".to_owned(),
                End::Open(reason) | End::Refused(reason) => reason,
            };
            if self.is_possible(&state)? {
                return Err(GaveUp::because(reason));
            }
        }
        if results.is_empty() {
            return Err(GaveUp::because("the program never returns a value"));
        }
        Ok(results)
    }

    /// An input for which a program returns 0 in one of the ways that it can go. It was run.
    fn zero(
        &mut self,
        side: &mut Side,
        program: TermId,
        (state, value): (&State, ValueId),
    ) -> Result<Option<TermId>, GaveUp> {
        let values = &mut self.context.values;
        let zero = values.small(values.width(value), 0);
        let mut path = state.path.clone();
        path.push(values.equal(value, zero));
        let index = match self.possible(&path, &state.witnesses) {
            Possible::No => return Ok(None),
            Possible::Yes(index) => index,
            Possible::Maybe(why) => return Err(why),
        };
        self.confirm(side, program, (&BigUint::ZERO, index)).map(Some)
    }

    /// The input with this number, if running the program on it really gives this result.
    pub(crate) fn confirm(
        &mut self,
        side: &mut Side,
        program: TermId,
        (wanted, index): (&BigUint, usize),
    ) -> Result<TermId, GaveUp> {
        let input = self.input_term(side, index, MOST_CALLS)?;
        let last = self.run(side, program, input)?;
        if let End::Returned(Some(value)) = self.end(side, last)
            && self.context.values.as_number(value) == Some(wanted)
        {
            // Only what the calls give that there really are.
            return self.input_term(side, index, side.calls(last).len());
        }
        let reason = "Z3 has found an input, but running the program on it gives something else";
        Err(GaveUp::because(reason))
    }

    /// The numbers that some values can be, with an input for each.
    fn all_numbers(
        &mut self,
        results: &[(State, ValueId)],
        most: usize,
    ) -> Result<BTreeMap<BigUint, usize>, GaveUp> {
        let mut found = BTreeMap::new();
        for (state, value) in results {
            for (number, index) in self.numbers(state, *value, most)? {
                let number = self.context.values.as_number(number).cloned();
                found.entry(number.expect("it was made as one")).or_insert(index);
            }
        }
        if found.len() > most {
            return Err(GaveUp::because(format!("it takes more than {most} values")));
        }
        Ok(found)
    }

    /// What a finished run does, if there is an input for it.
    fn case(&mut self, side: &Side, state: &State) -> Result<Option<Case>, GaveUp> {
        if !self.is_possible(state)? {
            return Ok(None);
        }
        let end = self.end(side, state.term);
        let written = [("<registers>", "register"), ("<memory>", MEMORY)]
            .map(|(cell, name)| (name, self.written(side, state, cell)));
        let mut calls = Vec::new();
        for call in side.calls(state.term) {
            calls.push(self.call(side, &call));
        }
        let mut printer = Printer::new(&mut self.context.values);
        let end = match end {
            End::Returned(None) => "returned".to_owned(),
            End::Returned(Some(value)) => format!("returned({})", printer.print(value)),
            End::Undefined(why) => format!("undefined({why:?})"),
            End::Open(why) | End::Refused(why) => return Err(GaveUp::because(why)),
        };
        let when = printer.conditions(&state.path);
        let writes = written.into_iter().flat_map(|(name, chunks)| {
            chunks.into_iter().map(move |(address, chunk)| (name, address, chunk))
        });
        let writes = writes.map(|(name, address, chunk)| {
            let place = format!("{name}[{}, {}]", printer.print(address), chunk.place.size);
            (place, printer.print(chunk.value))
        });
        let writes = writes.collect();
        Ok(Some(Case { when, end, calls, writes }))
    }

    /// A call in words, such as `0x401000(a0 + 1)`.
    fn call(&mut self, side: &Side, call: &Call) -> String {
        let mut print = |term| match self.context.value(&side.store, term) {
            Ok(value) => Printer::new(&mut self.context.values).print(value),
            Err(_) => side.print(term),
        };
        let target = print(call.target);
        let arguments: Vec<String> = call.arguments.iter().map(|&term| print(term)).collect();
        format!("{target}({})", arguments.join(", "))
    }

    /// What was written in the memory of a cell, with the address of each piece.
    fn written(&mut self, side: &Side, state: &State, cell: &str) -> Vec<(ValueId, Chunk)> {
        let term = side.cell(state.term, cell).filter(|&term| handle(&side.store, term).is_some());
        let memory =
            term.map(|term| self.context.memory_of(&side.store, side.engine.names(), term));
        let Some(Ok(memory)) = memory else { return Vec::new() };
        let address = |chunk: Chunk| (chunk.place.address(&mut self.context.values, 0), chunk);
        memory.chunks.into_iter().map(address).collect()
    }
}
