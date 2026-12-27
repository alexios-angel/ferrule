//! Starts a program on an unknown or a known input, and reads how it has ended.
//!
//! The definition says both in the terms of `observe.k`.

use crate::explore::Side;
use crate::hooks::Context;
use crate::memory::{Memory, Start};
use crate::question::{GaveUp, Question, stopped};
use crate::state::State;
use crate::value::{Node, ValueId};
use ferrule_engine::Input;
use ferrule_term::{SortId, Store, SymbolId, TermId, View};
use num_bigint::BigUint;
use std::collections::BTreeMap;

/// The names of the memory that a caller can see, and of the registers.
pub(crate) const MEMORY: &str = "memory";
const REGISTERS: &str = "registers";

/// Bytes by their address.
type Bytes = BTreeMap<BigUint, u8>;

/// How a run has ended.
pub(crate) enum End {
    Returned(Option<ValueId>),
    /// Nobody may rely on what happens then.
    Undefined(String),
    /// It isn't known what happens then.
    Open(String),
}

impl Side<'_> {
    fn symbol(&self, name: &str) -> Option<SymbolId> {
        let at = self.engine.names().iter().position(|own| own == name)?;
        Some(SymbolId(u32::try_from(at).expect("symbols have numbers")))
    }

    fn required(&self, name: &str) -> Result<SymbolId, GaveUp> {
        self.symbol(name).ok_or_else(|| {
            GaveUp::because(format!("the definition has no {name:?}; observe.k says what it needs"))
        })
    }

    fn apply(&mut self, name: &str, args: &[TermId]) -> Result<TermId, GaveUp> {
        let symbol = self.required(name)?;
        Ok(self.store.app(symbol, args))
    }

    fn argument_sort(&self, name: &str, index: usize) -> Result<SortId, GaveUp> {
        let symbol = self.required(name)?;
        let sort = self.engine.definition().symbol(symbol).args.get(index).copied();
        sort.ok_or_else(|| GaveUp::because(format!("{name:?} isn't as in observe.k")))
    }

    fn string(&self, term: TermId) -> String {
        match self.store.view(term) {
            View::String(text) => text.to_owned(),
            _ => self.print(term),
        }
    }

    /// The input of a program, with nothing that its calls answer.
    fn input(
        &mut self,
        arguments: &[TermId],
        memory: TermId,
        registers: TermId,
    ) -> Result<TermId, GaveUp> {
        let list = self.argument_sort("input", 0)?;
        let arguments = self.store.list(list, arguments);
        let answers = self.store.list(list, &[]);
        self.apply("input", &[arguments, memory, answers, registers])
    }

    /// A memory with these bytes, and zeros everywhere else.
    fn zeros(&mut self, bytes: &Bytes) -> Result<TermId, GaveUp> {
        let sort = self.argument_sort("zeros", 0)?;
        let map = write_map(&mut self.store, sort, bytes);
        self.apply("zeros", &[map])
    }

    /// The only thing in the cell `<k>`: its name and its arguments.
    fn only_item(&self, term: TermId) -> Option<(&str, &[TermId])> {
        let View::App { args: &[first, rest], .. } = self.store.view(self.cell(term, "<k>")?)
        else {
            return None;
        };
        match (self.store.view(first), self.store.view(rest)) {
            (View::App { symbol, args }, View::App { args: [], .. }) => {
                Some((&self.engine.names()[symbol.0 as usize], args))
            }
            _ => None,
        }
    }
}

impl Question<'_> {
    /// The first configuration of a program whose arguments, registers and memory aren't known.
    pub(crate) fn start(&mut self, side: &mut Side, program: TermId) -> Result<State, GaveUp> {
        let arguments = self.unknown_arguments(side, program)?;
        let [memory, registers] = self.unknown_memories(side)?;
        let input = side.input(&arguments, memory, registers)?;
        let limits = self.limits();
        let Side { engine, store } = side;
        let term = engine.start(store, program, Input::Term(input)).map_err(GaveUp::because)?;
        let term =
            engine.evaluate_unknown(store, term, limits, self.interrupted, &mut self.context);
        let term = term.map_err(|stop| stopped(stop, engine.definition(), store))?;
        Ok(State::new(term, (0..self.inputs.len()).collect()))
    }

    fn unknown_arguments(
        &mut self,
        side: &mut Side,
        program: TermId,
    ) -> Result<Vec<TermId>, GaveUp> {
        let sort = side.argument_sort("returned", 0)?;
        let widths = side.apply("parameterWidths", &[program])?;
        let widths = side.engine.evaluate(&mut side.store, widths, self.limits(), self.interrupted);
        let widths = widths.map_err(|stop| stopped(stop, side.engine.definition(), &side.store))?;
        let mut arguments = Vec::new();
        for (index, width) in side.store.parts(widths).into_iter().enumerate() {
            let width = match side.store.view(width) {
                View::Int(width) => u32::try_from(&*width.to_big()).unwrap_or(0),
                _ => 0,
            };
            if width == 0 {
                return Err(GaveUp::because("the program has a parameter without a width"));
            }
            let value = self.context.values.input(&format!("a{index}"), width);
            arguments.push(self.context.bits_term(&mut side.store, sort, value));
        }
        Ok(arguments)
    }

    fn unknown_memories(&mut self, side: &mut Side) -> Result<[TermId; 2], GaveUp> {
        let sort = side.argument_sort("input", 1)?;
        Ok([MEMORY, REGISTERS].map(|name| {
            let index = self.context.memory_index(Memory::new(Start::Input(name.into())));
            Context::memory_term(&mut side.store, sort, index)
        }))
    }

    /// How a finished run has ended.
    pub(crate) fn end(&mut self, side: &Side, term: TermId) -> End {
        match side.only_item(term) {
            Some(("returnedNothing", [])) => return End::Returned(None),
            Some(("returned", &[value])) => {
                if let Ok(value) = self.context.value(&side.store, value) {
                    return End::Returned(Some(value));
                }
            }
            Some(("undefined", &[why])) => return End::Undefined(side.string(why)),
            Some(("unspecified", &[why])) => {
                return End::Open(format!("this isn't specified: {}", side.string(why)));
            }
            _ => {}
        }
        match side.cell(term, "<k>") {
            Some(cell) => End::Open(format!("no rule fits this: {}", shorten(&side.print(cell)))),
            None => End::Open("the configuration has no cell <k>".to_owned()),
        }
    }

    /// An input as a term that the program can be run with.
    pub(crate) fn input_term(&mut self, side: &mut Side, index: usize) -> Result<TermId, GaveUp> {
        let mut arguments = BTreeMap::new();
        let (mut memory, mut registers) = (Bytes::new(), Bytes::new());
        for value in self.context.values.all() {
            match self.context.values.node(value).clone() {
                Node::Input(name) => {
                    let at = name.strip_prefix('a').and_then(|at| at.parse::<usize>().ok());
                    let number = self.context.values.evaluate(value, &mut self.inputs[index]);
                    let bits = side.store.bits(self.context.values.width(value), &number);
                    arguments.extend(at.map(|at| (at, bits)));
                }
                Node::Byte(name, address) if *name == *MEMORY => {
                    memory.extend(self.byte(value, address, index));
                }
                Node::Byte(name, address) if *name == *REGISTERS => {
                    registers.extend(self.byte(value, address, index));
                }
                _ => {}
            }
        }
        let (memory, registers) = (side.zeros(&memory)?, side.zeros(&registers)?);
        side.input(&arguments.into_values().collect::<Vec<_>>(), memory, registers)
    }

    /// Where a byte of an input is, and which it is, unless it is 0.
    fn byte(&mut self, value: ValueId, address: ValueId, index: usize) -> Option<(BigUint, u8)> {
        let (values, input) = (&mut self.context.values, &mut self.inputs[index]);
        let byte = u8::try_from(values.evaluate(value, input)).expect("a byte has 8 bits");
        (byte != 0).then(|| (values.evaluate(address, input), byte))
    }

    /// Runs a program on an input without any unknown value.
    pub(crate) fn run(
        &mut self,
        side: &mut Side,
        program: TermId,
        input: TermId,
    ) -> Result<TermId, GaveUp> {
        let limits = self.limits();
        let Side { engine, store } = side;
        let start = engine.start(store, program, Input::Term(input)).map_err(GaveUp::because)?;
        let run = engine
            .run(store, start, u64::MAX, limits, self.interrupted)
            .map_err(|stop| stopped(stop, engine.definition(), store))?;
        self.count_steps(run.steps);
        Ok(run.term)
    }

    /// What a program returns for an input, by running it. `None` if it doesn't return a value.
    pub(crate) fn result_for(
        &mut self,
        side: &mut Side,
        program: TermId,
        input: TermId,
    ) -> Result<Option<BigUint>, GaveUp> {
        let end = self.run(side, program, input)?;
        Ok(match self.end(side, end) {
            End::Returned(Some(value)) => self.context.values.as_number(value).cloned(),
            _ => None,
        })
    }
}

fn shorten(text: &str) -> String {
    match text.char_indices().nth(300) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// A map from addresses to the bytes that start there.
fn write_map(store: &mut Store, sort: SortId, bytes: &Bytes) -> TermId {
    let mut runs: Vec<(BigUint, Vec<u8>)> = Vec::new();
    for (address, &byte) in bytes {
        match runs.last_mut() {
            Some((start, run)) if &*start + run.len() == *address => run.push(byte),
            _ => runs.push((address.clone(), vec![byte])),
        }
    }
    let mut map = store.empty_map(sort);
    for (address, run) in runs {
        let (key, value) = (store.int(&address.into()), store.bytes(&run));
        let View::Map(inside) = store.view(map) else { unreachable!("it was made as a map") };
        map = store.insert_entry(inside, key, value);
    }
    map
}
