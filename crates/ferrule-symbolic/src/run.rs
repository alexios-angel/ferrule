//! Starts a program on an unknown or a known input, and reads how it has ended.

use crate::gave_up::{GaveUp, stopped};
use crate::hooks::Context;
use crate::memory::{Frame, MEMORY, Memory, Place, Start};
use crate::question::Question;
use crate::side::{Bytes, End, Side, write_map};
use crate::state::State;
use crate::value::{self, Node, ValueId, Values};
use ferrule_engine::Input;
use ferrule_term::{Store, TermId, View};
use num_bigint::BigUint;
use std::collections::HashMap;
use std::sync::Arc;

/// The name of the registers, which are a memory as well.
const REGISTERS: &str = "registers";

/// So many calls can get an answer.
pub const MOST_CALLS: usize = 32;

/// The result of a call has this many bits, of which the program takes the lowest ones.
const WIDEST_RESULT: u32 = 128;

impl Question<'_> {
    /// The first configuration of a program with these arguments. Its registers, its memory and
    /// what its calls give aren't known.
    pub fn start(
        &mut self,
        side: &mut Side,
        program: TermId,
        arguments: &[ValueId],
    ) -> Result<State, GaveUp> {
        let sort = side.argument_sort("returned", 0)?;
        let mut terms = Vec::new();
        for &argument in arguments {
            terms.push(self.context.bits_term(&mut side.store, sort, argument));
        }
        let memories = self.unknown_memories(side, "")?;
        let answers = self.unknown_answers(side, "")?;
        let input = side.input(&terms, memories, &answers)?;
        let limits = self.limits();
        let Side { engine, store } = side;
        let term = engine.start(store, program, Input::Term(input)).map_err(GaveUp::because)?;
        let term =
            engine.evaluate_unknown(store, term, limits, self.interrupted, &mut self.context);
        let term = term.map_err(|stop| stopped(stop, engine.definition(), store))?;
        Ok(State::new(term, (0..self.inputs.len()).collect()))
    }

    /// What each call gives, which isn't known either. Calls with another `tag` are other calls.
    fn unknown_answers(&mut self, side: &mut Side, tag: &str) -> Result<Vec<TermId>, GaveUp> {
        let sort = side.argument_sort("returned", 0)?;
        let mut answers = Vec::new();
        for call in 0..MOST_CALLS {
            let result = self.context.values.input(&format!("r{tag}{call}"), WIDEST_RESULT);
            let result = self.context.bits_term(&mut side.store, sort, result);
            let [memory, registers] = self.unknown_memories(side, &format!("{tag}{}", call + 1))?;
            answers.push(side.answer(result, memory, registers)?);
        }
        Ok(answers)
    }

    /// The same configuration as if no call had been made yet, and none could be made.
    pub fn forget_calls(
        &mut self,
        side: &mut Side,
        configuration: TermId,
    ) -> Result<TermId, GaveUp> {
        let sort = side.argument_sort("input", 0)?;
        let none = side.store.list(sort, &[]);
        let term = side.with_cell(configuration, "<calls>", none);
        Ok(side.with_cell(term, "<answers>", none))
    }

    /// Lets a configuration make calls again. What they give has names with this tag.
    pub fn allow_calls(
        &mut self,
        side: &mut Side,
        configuration: TermId,
        tag: &str,
    ) -> Result<TermId, GaveUp> {
        let sort = side.argument_sort("input", 0)?;
        let answers = self.unknown_answers(side, tag)?;
        let answers = side.store.list(sort, &answers);
        Ok(side.with_cell(configuration, "<answers>", answers))
    }

    /// What a variable, a register or a stack slot has in a state.
    pub fn value_of(
        &mut self,
        side: &mut Side,
        state: &State,
        name: TermId,
    ) -> Result<ValueId, GaveUp> {
        let unknown = |side: &Side| GaveUp::because(format!("{} has no value", side.print(name)));
        let cell = side.argument_sort("valueOf", 1)?;
        let cell = side.of_sort(state.term, cell).ok_or_else(|| unknown(side))?;
        let term = side.apply("valueOf", &[name, cell])?;
        let limits = self.limits();
        self.context.aliasing.facts.clone_from(&state.facts);
        let Side { engine, store } = side;
        let term =
            engine.evaluate_unknown(store, term, limits, self.interrupted, &mut self.context);
        self.context.forget_step();
        let value = term.ok().and_then(|term| self.context.value(&side.store, term).ok());
        value.ok_or_else(|| unknown(side))
    }

    /// An unknown value for each argument, with as many bits as it has in one of the programs.
    pub fn arguments(
        &mut self,
        programs: &mut [(&mut Side, TermId)],
    ) -> Result<Vec<ValueId>, GaveUp> {
        let mut widest: Vec<u32> = Vec::new();
        for (side, program) in programs {
            for (index, width) in self.widths(side, *program)?.into_iter().enumerate() {
                match widest.get_mut(index) {
                    Some(widest) => *widest = width.max(*widest),
                    None => widest.push(width),
                }
            }
        }
        let values = &mut self.context.values;
        let named = widest.into_iter().enumerate();
        Ok(named.map(|(index, width)| values.input(&format!("a{index}"), width)).collect())
    }

    /// How many bits each argument has.
    fn widths(&mut self, side: &mut Side, program: TermId) -> Result<Vec<u32>, GaveUp> {
        let widths = side.apply("parameterWidths", &[program])?;
        let widths = side.engine.evaluate(&mut side.store, widths, self.limits(), self.interrupted);
        let widths = widths.map_err(|stop| stopped(stop, side.engine.definition(), &side.store))?;
        let mut all = Vec::new();
        for width in side.store.parts(widths) {
            let width = match side.store.view(width) {
                View::Int(width) => u32::try_from(&*width.to_big()).unwrap_or(0),
                _ => 0,
            };
            if width == 0 {
                return Err(GaveUp::because("the program has a parameter without a width"));
            }
            all.push(width);
        }
        Ok(all)
    }

    /// The memory and the registers at the start, or after the call with this number.
    fn unknown_memories(&mut self, side: &mut Side, call: &str) -> Result<[TermId; 2], GaveUp> {
        let sort = side.argument_sort("input", 1)?;
        Ok([MEMORY, REGISTERS].map(|name| {
            let start = Start::Input(format!("{name}{call}").into());
            let index = self.context.memory_index(Memory::new(start));
            Context::memory_term(&mut side.store, sort, index)
        }))
    }

    /// The stack frame that a program has for itself, if its language says so.
    pub fn frame(&mut self, side: &mut Side, program: TermId) -> Result<Option<Frame>, GaveUp> {
        if side.engine.find("stackFrame").is_none() {
            return Ok(None);
        }
        let [_, registers] = self.unknown_memories(side, "")?;
        let term = side.apply("stackFrame", &[program, registers])?;
        let limits = self.limits();
        let Side { engine, store } = side;
        let term =
            engine.evaluate_unknown(store, term, limits, self.interrupted, &mut self.context);
        let term = term.map_err(|stop| stopped(stop, engine.definition(), store))?;
        let parts = side.store.parts(term);
        let &[pointer, end] = &parts[..] else { return Ok(None) };
        let (Ok(pointer), View::Int(end)) =
            (self.context.value(&side.store, pointer), side.store.view(end))
        else {
            return Err(GaveUp::because("the stack pointer isn't known"));
        };
        let end = u64::try_from(&*end.to_big()).unwrap_or(0);
        Ok(Some(Frame { pointer: Place::new(&mut self.context.values, pointer, 0), end }))
    }

    /// How a finished run has ended.
    pub fn end(&mut self, side: &Side, term: TermId) -> End {
        match side.only_item(term) {
            Some(("returnedNothing", [])) => return End::Returned(None),
            Some(("returned", &[value])) => {
                if let Ok(value) = self.context.value(&side.store, value) {
                    return End::Returned(Some(value));
                }
            }
            Some(("undefined", &[why])) => return End::Undefined(side.string(why)),
            Some(("refused", &[why])) => return End::Refused(side.string(why)),
            Some(("unspecified", &[why])) => {
                return End::Open(format!("this isn't specified: {}", side.string(why)));
            }
            _ => {}
        }
        match side.cell(term, "<k>") {
            // Nothing else is wrong with it.
            _ if side.calls(term).is_ok_and(|calls| calls.len() == MOST_CALLS) => {
                End::Open(format!("there are more than {MOST_CALLS} calls"))
            }
            Some(cell) => End::Open(format!("no rule fits this: {}", shorten(&side.print(cell)))),
            None => End::Open("the configuration has no cell <k>".to_owned()),
        }
    }

    /// An input as a term that a program can be run with, with what the first `calls` calls give.
    pub fn input_term(
        &mut self,
        side: &mut Side,
        index: usize,
        calls: usize,
    ) -> Result<TermId, GaveUp> {
        let known = Known::of(&mut self.context.values, &mut self.inputs[index]);
        let mut arguments = Vec::new();
        while let Some(argument) = known.bits(&mut side.store, &format!("a{}", arguments.len())) {
            arguments.push(argument);
        }
        let memories = [side.zeros(&known.bytes(MEMORY))?, side.zeros(&known.bytes(REGISTERS))?];
        let mut answers = Vec::new();
        for call in 0..calls {
            let Some(result) = known.bits(&mut side.store, &format!("r{call}")) else { break };
            let sort = side.argument_sort("zeros", 0)?;
            // A zero counts here, because something else can have been there before the call.
            let written = known.bytes(&format!("{MEMORY}{}", call + 1));
            let written = write_map(&mut side.store, sort, &written);
            let registers = side.zeros(&known.bytes(&format!("{REGISTERS}{}", call + 1)))?;
            answers.push(side.answer(result, written, registers)?);
        }
        side.input(&arguments, memories, &answers)
    }

    /// The first configuration of a program for an input without any unknown value.
    pub fn first(
        &mut self,
        side: &mut Side,
        program: TermId,
        input: TermId,
    ) -> Result<TermId, GaveUp> {
        side.engine.start(&mut side.store, program, Input::Term(input)).map_err(GaveUp::because)
    }

    /// The configuration after one step, and whether it is the last one.
    pub fn step(&mut self, side: &mut Side, term: TermId) -> Result<(TermId, bool), GaveUp> {
        self.go_on(side, term, 1)
    }

    fn go_on(
        &mut self,
        side: &mut Side,
        term: TermId,
        depth: u64,
    ) -> Result<(TermId, bool), GaveUp> {
        let limits = self.limits();
        let Side { engine, store } = side;
        let run = engine
            .run(store, term, depth, limits, self.interrupted)
            .map_err(|stop| stopped(stop, engine.definition(), store))?;
        self.count_steps(run.steps);
        Ok((run.term, run.finished))
    }

    /// Runs a program on an input without any unknown value.
    pub fn run(
        &mut self,
        side: &mut Side,
        program: TermId,
        input: TermId,
    ) -> Result<TermId, GaveUp> {
        let start = self.first(side, program, input)?;
        Ok(self.go_on(side, start, u64::MAX)?.0)
    }
}

/// The values and the bytes of an input by their names.
#[derive(Default)]
struct Known {
    values: HashMap<Arc<str>, (u32, BigUint)>,
    bytes: HashMap<Arc<str>, Bytes>,
}

impl Known {
    /// Everything that the programs have looked at, for one input.
    fn of(values: &mut Values, input: &mut value::Input) -> Known {
        let mut known = Known::default();
        for each in values.all() {
            match values.node(each).clone() {
                Node::Input(name) => {
                    let number = values.evaluate(each, input);
                    known.values.insert(name, (values.width(each), number));
                }
                Node::Byte(name, address) => {
                    let byte = values.evaluate(each, input);
                    let byte = u8::try_from(byte).expect("a byte has 8 bits");
                    let address = values.evaluate(address, input);
                    known.bytes.entry(name).or_default().insert(address, byte);
                }
                _ => {}
            }
        }
        known
    }

    fn bytes(&self, name: &str) -> Bytes {
        self.bytes.get(name).cloned().unwrap_or_default()
    }

    fn bits(&self, store: &mut Store, name: &str) -> Option<TermId> {
        self.values.get(name).map(|(width, number)| store.bits(*width, number))
    }
}

fn shorten(text: &str) -> String {
    match text.char_indices().nth(300) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}
