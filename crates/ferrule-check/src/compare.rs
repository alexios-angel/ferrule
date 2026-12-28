//! What two finished runs did differently, as conditions on their input.
//!
//! This serves runs on unknown inputs and on known ones. For a known input every condition is just
//! true or false.

use ferrule_symbolic::{
    Aliasing, Call, End, Frame, GaveUp, Memory, Obstacle, Place, Question, Side, ValueId, Values,
};
use ferrule_term::{TermId, View};
use num_bigint::BigUint;
use std::fmt;

/// So many bytes below the stack pointer are taken for the stack. An input in which another pointer
/// points there says nothing about the two programs, so none is reported in which only those bytes
/// differ.
const STACK: u32 = 1 << 16;

/// An address, and how many bits it has.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Address(pub u32, pub BigUint);

/// Something in which two programs can differ.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum What {
    /// How many calls there are.
    CallCount,
    /// The function that is called, by the number of the call.
    Target(usize),
    /// An argument of a call.
    Argument(usize, usize),
    /// The memory that a call can see, at this address.
    MemoryAtCall(usize, Address),
    /// The proposed program does something undefined.
    Undefined(String),
    /// Whether the function returns, and what.
    Result,
    /// The memory at the end, at this address.
    Memory(Address),
}

impl What {
    /// The same with its address filled in.
    pub(crate) fn at(mut self, address: &BigUint) -> What {
        if let What::Memory(place) | What::MemoryAtCall(_, place) = &mut self {
            place.1 = address.clone();
        }
        self
    }
}

impl fmt::Display for What {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            What::CallCount => write!(f, "the number of calls"),
            What::Target(call) => write!(f, "the function that call {} calls", call + 1),
            What::Argument(call, index) => {
                write!(f, "argument {} of call {}", index + 1, call + 1)
            }
            What::MemoryAtCall(call, Address(_, address)) => {
                write!(f, "the memory at {address:#x} before call {}", call + 1)
            }
            What::Undefined(why) => write!(f, "undefined behaviour: {why}"),
            What::Result => write!(f, "the result"),
            What::Memory(Address(_, address)) => write!(f, "the memory at {address:#x} at the end"),
        }
    }
}

/// A place where the programs may differ. The address in `what` isn't filled in yet.
pub(crate) struct Suspect {
    pub(crate) what: What,
    /// They differ for an input for which this holds, and for no other one.
    pub(crate) differs: ValueId,
    /// The same without the inputs in which a pointer points into the unused part of the stack.
    pub(crate) clearly: ValueId,
    /// Where, for a difference in memory.
    pub(crate) address: Option<ValueId>,
}

/// What a run did, as far as another program can be compared with it.
pub(crate) struct Seen {
    pub(crate) end: End,
    pub(crate) calls: Vec<SeenCall>,
    pub(crate) memory: Memory,
}

pub(crate) struct SeenCall {
    target: Target,
    arguments: Vec<ValueId>,
    memory: Memory,
}

/// An address, or a name that the definition uses.
#[derive(PartialEq, Eq)]
enum Target {
    Address(ValueId),
    Name(String),
}

/// Reads what is in the cells of a configuration.
pub(crate) fn observe(
    question: &mut Question,
    side: &Side,
    configuration: TermId,
) -> Result<Seen, GaveUp> {
    let end = question.end(side, configuration);
    let mut calls = Vec::new();
    for call in side.calls(configuration)? {
        calls.push(observe_call(question, side, &call)?);
    }
    let memory = read_memory(question, side, side.needed_cell(configuration, "<memory>")?)?;
    Ok(Seen { end, calls, memory })
}

fn observe_call(question: &mut Question, side: &Side, call: &Call) -> Result<SeenCall, GaveUp> {
    let context = &mut question.context;
    let target = match side.store.view(call.target) {
        View::Bits(_) | View::Unknown { .. } => match context.value(&side.store, call.target) {
            Ok(value) => Target::Address(value),
            Err(_) => return Err(GaveUp::because("the target of a call isn't known")),
        },
        // What people read could be the same for two targets.
        _ => Target::Name(side.engine.definition().print(&side.store, call.target).to_string()),
    };
    let arguments = call.arguments.iter().map(|&argument| {
        let value = context.value(&side.store, argument);
        value.map_err(|_| GaveUp::because("an argument of a call isn't a machine value"))
    });
    let arguments = arguments.collect::<Result<_, _>>()?;
    Ok(SeenCall { target, arguments, memory: read_memory(question, side, call.memory)? })
}

fn read_memory(question: &mut Question, side: &Side, memory: TermId) -> Result<Memory, GaveUp> {
    let names = side.engine.names();
    let memory = question.context.memory_of(&side.store, names, memory);
    memory.map_err(|_| GaveUp::because("the memory at the end isn't known"))
}

/// Why two runs can't be compared yet, or at all.
pub(crate) enum Problem {
    /// It depends on whether two addresses meet.
    Obstacle(Obstacle),
    GaveUp(GaveUp),
}

impl From<Obstacle> for Problem {
    fn from(obstacle: Obstacle) -> Problem {
        Problem::Obstacle(obstacle)
    }
}

/// Compares two runs and collects everything in which they may differ, in the order in which it
/// happened.
pub(crate) struct Comparison<'a> {
    pub(crate) values: &'a mut Values,
    pub(crate) aliasing: &'a mut Aliasing,
    /// The stack frames of the programs that have one.
    pub(crate) frames: &'a [Frame],
    pub(crate) suspects: Vec<Suspect>,
}

impl Comparison<'_> {
    /// Compares everything. The original has returned.
    pub(crate) fn all(&mut self, original: &Seen, proposed: &Seen) -> Result<(), Problem> {
        if self.is_undefined(original, proposed)? {
            return Ok(());
        }
        self.calls(original, proposed, original.calls.len().max(proposed.calls.len()))?;
        if self.is_settled() {
            return Ok(());
        }
        if let (End::Returned(a), End::Returned(b)) = (&original.end, &proposed.end) {
            self.results(*a, *b)?;
        }
        if matches!(proposed.end, End::Returned(_)) {
            self.memories(&original.memory, &proposed.memory, true, &What::Memory)?;
        }
        Ok(())
    }

    /// Compares two runs that have stopped at a meeting point. What is in the stack frames is looked
    /// at there.
    pub(crate) fn meeting(&mut self, original: &Seen, proposed: &Seen) -> Result<(), Problem> {
        if original.memory.start != proposed.memory.start {
            return Err(Problem::GaveUp(GaveUp::because("the calls in a loop don't match")));
        }
        self.calls(original, proposed, original.calls.len().max(proposed.calls.len()))?;
        self.memories(&original.memory, &proposed.memory, true, &What::Memory)
    }

    /// Compares two runs of which only the original has come to a meeting point.
    pub(crate) fn no_meeting(&mut self, original: &Seen, proposed: &Seen) -> Result<(), Problem> {
        if !self.is_undefined(original, proposed)? {
            self.always(What::Result);
        }
        Ok(())
    }

    /// Whether the proposed program ends without a meaning, which is a difference.
    fn is_undefined(&mut self, original: &Seen, proposed: &Seen) -> Result<bool, Problem> {
        let End::Undefined(why) = &proposed.end else { return Ok(false) };
        self.calls(original, proposed, original.calls.len().min(proposed.calls.len()))?;
        self.always(What::Undefined(why.clone()));
        Ok(true)
    }

    /// Compares the first calls. If one of the runs has fewer of them, that is a difference.
    pub(crate) fn calls(&mut self, a: &Seen, b: &Seen, count: usize) -> Result<(), Problem> {
        for (at, (a, b)) in a.calls.iter().zip(&b.calls).take(count).enumerate() {
            self.call(at, a, b)?;
            if self.is_settled() {
                return Ok(());
            }
        }
        if a.calls.len().min(count) != b.calls.len().min(count) {
            self.always(What::CallCount);
        }
        Ok(())
    }

    /// Whether the runs differ for every input that gets here. Then the rest says nothing.
    fn is_settled(&self) -> bool {
        let last = self.suspects.last();
        last.and_then(|last| self.values.as_number(last.differs))
            .is_some_and(|number| number.bit(0))
    }

    fn call(&mut self, at: usize, a: &SeenCall, b: &SeenCall) -> Result<(), Problem> {
        match (&a.target, &b.target) {
            (&Target::Address(a), &Target::Address(b)) => self.values(What::Target(at), a, b)?,
            (a, b) if a == b => {}
            _ => self.always(What::Target(at)),
        }
        if self.is_settled() {
            return Ok(());
        }
        if a.arguments.len() != b.arguments.len() {
            let reason = format!("call {} has another number of arguments on each side", at + 1);
            return Err(Problem::GaveUp(GaveUp::because(reason)));
        }
        for (index, (&a, &b)) in a.arguments.iter().zip(&b.arguments).enumerate() {
            self.values(What::Argument(at, index), a, b)?;
        }
        let hides_frame = !self.shows_frame(a) && !self.shows_frame(b);
        self.memories(&a.memory, &b.memory, hides_frame, &|address| What::MemoryAtCall(at, address))
    }

    /// Whether the called function can have got an address in the stack frame of its caller.
    fn shows_frame(&self, call: &SeenCall) -> bool {
        let is_frame = |place: Place| {
            self.frames.iter().any(|frame| frame.has(place, self.values.width(place.base)))
        };
        let chunks = call.memory.chunks.iter().filter(|chunk| !is_frame(chunk.place));
        let mut given = call.arguments.iter().copied().chain(chunks.map(|chunk| chunk.value));
        call.memory.is_shared
            || given.any(|value| {
                self.frames.iter().any(|f| self.values.share_unknowns(value, f.pointer.base))
            })
    }

    fn results(&mut self, a: Option<ValueId>, b: Option<ValueId>) -> Result<(), Problem> {
        match (a, b) {
            (Some(a), Some(b)) => self.values(What::Result, a, b),
            (None, None) => Ok(()),
            _ => Err(Problem::GaveUp(GaveUp::because("only one of the programs has a result"))),
        }
    }

    fn values(&mut self, what: What, a: ValueId, b: ValueId) -> Result<(), Problem> {
        let widths = [a, b].map(|value| self.values.width(value));
        if widths[0] != widths[1] {
            let reason =
                format!("{what} has {} bits on one side and {} on the other", widths[0], widths[1]);
            return Err(Problem::GaveUp(GaveUp::because(reason)));
        }
        let same = self.values.equal(a, b);
        let differs = self.values.not(same);
        self.suspects.push(Suspect { what, differs, clearly: differs, address: None });
        Ok(())
    }

    fn always(&mut self, what: What) {
        let differs = self.values.bool(true);
        self.suspects.push(Suspect { what, differs, clearly: differs, address: None });
    }

    /// Compares two memories at every place that either program has written. Everywhere else both
    /// still have the same bytes.
    fn memories(
        &mut self,
        a: &Memory,
        b: &Memory,
        hides_frame: bool,
        what: &dyn Fn(Address) -> What,
    ) -> Result<(), Problem> {
        if a.start != b.start {
            // An earlier call has a difference already.
            return Ok(());
        }
        for (place, big) in a.places_with(b, self.values) {
            let width = self.values.width(place.base);
            let is_own = |frame: &Frame| frame.has(place, width) && !self.is_known(place);
            if hides_frame && self.frames.iter().any(is_own) {
                continue;
            }
            let a = a.load(self.values, self.aliasing, place, big)?;
            let b = b.load(self.values, self.aliasing, place, big)?;
            self.bytes(what(Address(width, BigUint::ZERO)), place, a, b);
        }
        Ok(())
    }

    /// Compares what both programs have at a place in memory.
    fn bytes(&mut self, what: What, place: Place, a: ValueId, b: ValueId) {
        let same = self.values.equal(a, b);
        let differs = self.values.not(same);
        let address = place.address(self.values, 0);
        let mut clearly = differs;
        for frame in self.frames {
            let outside = self.is_outside(*frame, address);
            clearly = self.values.and(clearly, outside);
        }
        self.suspects.push(Suspect { what, differs, clearly, address: Some(address) });
    }

    /// Whether an address is just a number, so that nothing says to what it belongs.
    fn is_known(&self, place: Place) -> bool {
        self.values.as_number(place.base).is_some()
    }

    fn is_outside(&mut self, frame: Frame, address: ValueId) -> ValueId {
        let width = self.values.width(address);
        let pointer = frame.pointer.address(self.values, 0);
        let size = self.values.number(width, &STACK.into());
        let lowest = self.values.minus(pointer, size);
        let distance = self.values.minus(address, lowest);
        let end = self.values.number(width, &(BigUint::from(STACK) + frame.end));
        let inside = self.values.below(distance, end);
        self.values.not(inside)
    }
}
