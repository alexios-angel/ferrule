//! The instructions that rules are compiled to.
//!
//! A function, and the set of all rewrite rules, starts with a decision tree. It looks at each part
//! of the term once and ends at a rule that fits. The rule's side condition and right side follow
//! as instructions that work on a stack. A decision jumps, and all others go on to the next
//! instruction.

use crate::compile::Way;
use crate::outline::Outline;
use ferrule_builtins::Builtin;
use ferrule_term::{SortId, SymbolId, TermId};

/// The number of an instruction.
pub(crate) type Pc = u32;

/// The number of a register, counted from the start of the current call.
pub(crate) type Register = u32;

/// The instructions for one definition.
#[derive(Default)]
pub(crate) struct Code {
    pub(crate) instructions: Vec<Instruction>,
    pub(crate) tables: Vec<Table>,
    pub(crate) functions: Vec<Function>,
    /// The rewrite rules, with the parts of the configuration in the first registers.
    pub(crate) step: Function,
    /// What is around those parts.
    pub(crate) outline: Outline,
    /// How each symbol is computed.
    pub(crate) ways: Vec<Way>,
}

/// Where the instructions of a function start, and how much room they need.
#[derive(Clone, Copy, Default)]
pub(crate) struct Function {
    pub(crate) start: Pc,
    /// The arguments are in the first registers.
    pub(crate) registers: u32,
}

#[derive(Clone, Copy)]
pub(crate) enum Instruction {
    /// Finds the symbol of a term in a table, and puts its arguments into registers from `to` on.
    Symbol {
        term: Register,
        table: u32,
        to: Register,
        otherwise: Pc,
    },
    /// The same for a single symbol, which is the common case.
    OneSymbol {
        term: Register,
        symbol: SymbolId,
        to: Register,
        then: Pc,
        otherwise: Pc,
    },
    /// Finds a value in a table.
    Value {
        term: Register,
        table: u32,
        otherwise: Pc,
    },
    /// Whether two terms are the same.
    Same {
        a: Register,
        b: Register,
        then: Pc,
        otherwise: Pc,
    },
    /// Whether a term belongs to a sort.
    Sort {
        term: Register,
        sort: SortId,
        then: Pc,
        otherwise: Pc,
    },
    /// Takes items from both ends of a list. `exact` says that nothing else may be in it.
    Items {
        list: Register,
        shape: Shape,
        to: Register,
        then: Pc,
        otherwise: Pc,
    },
    /// Finds a key in a map, or an item in a set, and puts its value into a register.
    Lookup {
        map: Register,
        key: Register,
        to: Register,
        then: Pc,
        otherwise: Pc,
    },
    /// Whether a map or a set has this many entries.
    Size {
        map: Register,
        size: u32,
        then: Pc,
        otherwise: Pc,
    },
    /// Tries the entries of a map or a set one after another. The key and the value go into the
    /// registers from `to` on. When none is left, goes on at `otherwise`.
    Choose {
        map: Register,
        to: Register,
        then: Pc,
        otherwise: Pc,
    },
    /// The last `Choose` tries its next entry.
    Next,

    /// Takes a term from the stack into a register.
    Store {
        to: Register,
    },
    /// Puts a register on the stack.
    Copy {
        from: Register,
    },
    /// Puts a constant on the stack.
    Constant {
        term: TermId,
    },
    /// Puts the part of a list on the stack that `Items` left.
    Middle {
        list: Register,
        shape: Shape,
    },
    /// Takes the arguments from the stack and builds a term.
    Build {
        symbol: SymbolId,
        count: u32,
    },
    /// Takes parts from the stack and puts them together. A one in `lists` marks a part that is a
    /// list itself, the last part first.
    List {
        sort: SortId,
        count: u32,
        lists: u64,
    },
    /// Takes a key and a value from the stack and adds them to the map below. `fresh` says that the
    /// key must not be there yet.
    Insert {
        fresh: bool,
    },
    /// Takes an item from the stack and adds it to the set below.
    InsertItem,
    /// Takes a key from the stack and removes it from the map or the set below.
    Remove,
    /// Computes a built-in operation.
    Builtin {
        builtin: &'static Builtin,
        symbol: SymbolId,
        count: u32,
    },
    /// Calls a function.
    Call {
        function: u32,
        count: u32,
    },
    /// Calls a function whose result is the result of this one.
    TailCall {
        function: u32,
        count: u32,
    },
    /// An operation that isn't there. It only matters when it is reached.
    Unsupported {
        symbol: SymbolId,
    },
    /// Takes a Boolean from the stack, and jumps if it is false.
    JumpUnless {
        otherwise: Pc,
    },
    /// The first argument of an "and" or an "or" is on the stack. Jumps if it is `value`, and
    /// leaves it there. Takes it if it is the opposite. If it isn't known, the second argument is
    /// computed as well.
    JumpKeeping {
        symbol: SymbolId,
        value: bool,
        to: Pc,
    },
    Jump {
        to: Pc,
    },
    /// Both arguments of an "and" or an "or" are on the stack, if the first one didn't decide it.
    /// Otherwise there is only the result.
    Both,
    /// A rule was chosen, and only its right side is left to build.
    Chosen,
    /// The result of a function is on the stack.
    Return,
    /// The parts of the next configuration are on the stack.
    Step,
    /// The next configuration is on the stack, and there may be others.
    Found {
        then: Pc,
    },
    /// Stops if a rule with a smaller priority was found, because this one comes after it.
    Priority {
        priority: u32,
    },
    /// No rule fits the configuration.
    Finished,
    /// No rule fits this call.
    Undefined {
        symbol: SymbolId,
        count: u32,
    },
    /// No rule fits this constructor, so it stays as it is.
    Keep {
        symbol: SymbolId,
        count: u32,
    },
}

/// How many items a pattern takes from the ends of a list.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Shape {
    pub(crate) front: u16,
    pub(crate) back: u16,
    pub(crate) exact: bool,
}

/// Where to go on for each symbol, or for each value.
pub(crate) enum Table {
    /// The first symbol, and one place for each symbol from there on. 0 means that it isn't there.
    Symbols(u32, Vec<Pc>),
    /// Sorted by the number of the value.
    Values(Vec<(TermId, Pc)>),
}
