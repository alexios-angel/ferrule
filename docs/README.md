# The guide

What Ferrule can be asked, how to ask it, and what each answer promises. The [front page](../README.md)
says what Ferrule is and how to get it. [The design](design.md) says why it is as it is.

- [A program is data](#a-program-is-data)
- [Ask about every input](#ask-about-every-input)
- [Compare two programs](#compare-two-programs)
- [Compare loops](#compare-loops)
- [Check a rewrite rule](#check-a-rewrite-rule)
- [About every answer](#about-every-answer)
- [Prove a claim](#prove-a-claim)
- [Bring your own language](#bring-your-own-language)
- [From Rust](#from-rust)
- [On the command line](#on-the-command-line)

## A program is data

A program is ordinary Python data. A tuple is the name of a constructor and its arguments, a list is a
list, and a dict is a map. This is what `lea eax, [rdi+rsi*2]; ret` does, in p-code:

```python
from ferrule import Definition, LimitError, Limits, Term

pcode = Definition.builtin("pcode")

EAX, EDI, ESI = (("register", offset, 4) for offset in (0x00, 0x38, 0x30))
RSP, TEMPORARY = ("register", 0x20, 8), ("unique", 0, 8)
code = {
    0x1000: (
        "instruction",
        [
            ("INT_LEFT", ("unique", 0, 4), ESI, ("const", 1, 4)),
            ("INT_ADD", EAX, EDI, ("unique", 0, 4)),
        ],
        0x1003,
    ),
    0x1003: (
        "instruction",
        [
            ("LOAD", TEMPORARY, "ram", RSP),
            ("INT_ADD", RSP, RSP, ("const", 8, 8)),
            ("RETURN", TEMPORARY),
        ],
        0x1004,
    ),
}
# The parameters, the result, the stack pointer, where the address to return to is, how many bytes
# returning takes from the stack, and the registers that keep their value.
interface = ("interface", [EDI, ESI], EAX, RSP, ("stack", 0, 8), 8, [("register", 0x28, 8)])
original = pcode.term(("function", 0x1000, code, interface, {}))
```

What a decompiler proposes for it can be text or data:

```python
tree = Definition.builtin("tree", language="c")
proposed = tree.parse("int32 f(int32 a, int32 b) { return a + b * 2; }")

a, b = "a", "b"
int32 = ("int32",)
same = (
    "function",
    [],
    int32,
    "f",
    [("param", int32, a), ("param", int32, b)],
    ("block", [("return", ("add", a, ("mul", b, 2)))]),
)
assert tree.term(same) == proposed
```

`run` applies rules until none fits. A function gets its arguments, the memory by address, what each
function that it calls answers, and the registers:

```python
def result(definition: Definition, function: Term, *arguments: int) -> str:
    registers = ("zeros", {0x20: (0x8000).to_bytes(8, "little")})
    bits = [("bits", argument, 32) for argument in arguments]
    end = definition.run(function, ("input", bits, ("zeros", {}), [], registers))
    (cell,) = end.term.findall("<k>")
    return str(cell.args[0])


for arguments in ((3, 4), (2**31 - 1, 1)):
    print(result(pcode, original, *arguments), result(tree, proposed, *arguments))
```

```text
returned(11p32) returned(11p32)
returned(2147483649p32) undefined("a signed overflow")
```

`11p32` is the number 11 in 32 bits. The C that was proposed isn't the same, because C doesn't say what
a signed overflow gives. `language="c-wrapv"` is C in which signed numbers wrap.

Every question can have limits. A run that needs more raises an error, and is never half an answer:

```python
forever = tree.parse("void f() { while (true) ; }")
try:
    tree.run(
        forever,
        ("input", [], ("zeros", {}), [], ("zeros", {})),
        limits=Limits(steps=1000, seconds=2, memory=100 << 20),
    )
except LimitError as error:
    print(error)
```

```text
the limit on steps was reached
```

`default=` turns objects of your own classes into data, as in `json.dumps`. Terms can be taken apart
with `match`, compared, hashed and pickled. `search` follows every rule that fits, not only the first
one. Long calls let other Python threads go on.

## Ask about every input

These questions help with code that was made hard to read. Nothing is known about the arguments,
registers and memory, and each answer holds for all of them.

```python
from ferrule import Always, GaveUp, NotAlways, Summary, Values

# Can this condition ever be false?
opaque = tree.parse("uint32 f(uint32 a, uint32 b) { return (a * (a + 1) & 1) == 0 || b == 7; }")
print(tree.always(opaque))

RAX, INDEX, TARGET = ("register", 0, 8), ("unique", 0, 8), ("unique", 8, 8)
jump = [
    ("INT_AND", INDEX, RAX, ("const", 3, 8)),
    ("INT_MULT", INDEX, INDEX, ("const", 16, 8)),
    ("INT_ADD", TARGET, INDEX, ("const", 0x1000, 8)),
    ("BRANCHIND", TARGET),
]
block = ("block", 0, {0: ("instruction", jump, 4)})
# Which values can this jump target take?
match pcode.values(block, TARGET, limits=Limits(seconds=2)):
    case Values(inputs):
        print([hex(value) for value in inputs])
    case GaveUp(reason):
        print(reason)

# What does this block work out?
swap = [("INT_XOR", to, EAX, ESI) for to in (EAX, ESI, EAX)]
summary = pcode.summarize(("block", 0, {0: ("instruction", swap, 4)}))
if isinstance(summary, Summary):
    print(summary.cases[0].writes)

# What does this function give for this input?
answer = tree.always(tree.parse("uint32 f(uint32 a) { return a != 77; }"))
if isinstance(answer, NotAlways):
    print(answer.input.args[0])

# What does it call, and with what?
calls = tree.summarize(
    tree.parse("extern 4096 int32 g(int32); int32 f(int32 a) { return g(a) & 255; }")
)
if isinstance(calls, Summary):
    print(calls.cases[0].calls, calls.cases[0].end)
```

```text
Always()
['0x1000', '0x1010', '0x1020', '0x1030']
{'register[0, 4]': 'register[48, 4]', 'register[48, 4]': 'register[0, 4]'}
ListItem(77p32)
('0x1000(a0)',) returned((uint32)(uint8)r0)
```

- An answer is never true or false by itself: `if answer:` raises an error, so that nobody takes
  "gave up" for a yes. A limit, or a "don't know" from Z3, always gives `GaveUp` with the reason.
- An input that is reported was tried: the program was run on it.
- An input for which the program is undefined doesn't count, such as one that overflows in C.
- Where two addresses may or may not be the same, both are followed. Too many such cases give
  `GaveUp`, and so does a loop whose end depends on an unknown value.
- `save_queries="folder"` keeps every question to Z3 as a file, to check it with another solver.

## Compare two programs

`equivalent` says whether the proposed program does the same as the original: the same result, the same
calls in the same order with the same arguments, and the same bytes in memory where a caller can see
them. Wherever the original is defined, the proposed program has to be defined too.

```python
from ferrule import Different, Same, equivalent

answer = equivalent(original, proposed, limits=Limits(seconds=2))
if answer.different:
    print(answer.input.args[0])
    print(answer.where)

wrapping = Definition.builtin("tree", language="c-wrapv")
match equivalent(original, wrapping.parse("int32 f(int32 a, int32 b) { return a + b * 2; }")):
    case Same():
        print("the same")
    case Different(input=numbers, where=where):
        print(numbers, where)
    case GaveUp(reason=reason):
        print(reason)
```

```text
ListItem(2480615912p32) ListItem(1832948318p32)
undefined behaviour: a signed overflow
  original: ends with returned(1851545252p32) (at 0x1003)
  proposed: ends with undefined("a signed overflow")
the same
```

The machine code wraps where C doesn't say what happens.

- `Same` is a proof for every input. `Different` comes with an input on which both programs were run.
  Everything else is `GaveUp`.
- The interface of a p-code function says which registers count. Other registers, and what is left on
  the unused part of the stack, don't.
- A function that is called can do anything to the memory that its caller has. It does the same on both
  sides if the arguments and the memory are the same.
- `assume=["private_frame"]` says that no pointer from outside points into the function's own stack
  frame. Most functions that keep something on the stack and write through a pointer need this.
  `"null_unmapped"` says that nothing is at address 0. Nothing is assumed by itself, and
  `answer.assumed` has what you said.
- `Definition.builtin("pcode", division="traps", conversion="smallest")` says what the processor does
  where p-code leaves it open. Without that, such a case is `GaveUp`.
- An address or line that the program has for a place is in `answer.where`.

## Compare loops

A loop that ends after a few rounds is followed to its end. Any other one needs a hint that says where
both programs are in the same round. In the tree, that is the line of the loop, given with `@`. In
p-code, it is any address in the loop. Here a compiler has turned a loop that counts up into one that
counts down:

```python
from ferrule import Match

EBX, ZERO, ONE = ("register", 0x18, 4), ("const", 0, 4), ("const", 1, 4)
IS_ZERO = ("register", 0x206, 1)
down = {
    0x2000: ("instruction", [("COPY", EAX, ZERO), ("COPY", EBX, EDI)], 0x2004),
    0x2004: ("instruction", [("INT_EQUAL", IS_ZERO, EBX, ZERO)], 0x2006),
    0x2006: ("instruction", [("CBRANCH", ("ram", 0x2010, 8), IS_ZERO)], 0x2008),
    0x2008: ("instruction", [("INT_ADD", EAX, EAX, ESI)], 0x200A),
    0x200A: ("instruction", [("INT_SUB", EBX, EBX, ONE)], 0x200C),
    0x200C: ("instruction", [("BRANCH", ("ram", 0x2004, 8))], 0x2010),
    0x2010: code[0x1003],
}
times = pcode.term(("function", 0x2000, down, interface, {}))
up = """uint32 f(uint32 n, uint32 k) {
  uint32 sum = 0;
  @ 3 for (uint32 i = 0; i < n; i++) sum += k;
  return sum;
}"""
hints = [Match(original=0x2004, proposed=3, variables={"sum": EAX})]
print(equivalent(times, tree.parse(up), matching=hints).same)
wrong = equivalent(times, tree.parse(up.replace("i = 0", "i = 1")), matching=hints)
print(wrong.different, wrong.input.args[0])
```

```text
True
True ListItem(8p32) ListItem(4294967285p32)
```

`variables` says which variable is which register or stack slot, and can be left out: Ferrule finds out
by itself what the values have to do with each other, and then proves it. So a wrong hint can only lead
to `GaveUp`. That is also the answer if

- the programs aren't in the same round at these places, such as a `while` against a `do` whose first
  test is outside of the loop,
- it takes a bound on a sum or a product to know that nothing overflows, or
- an inner loop has no hint and goes on for thousands of rounds.

Two programs that never end are the same if every round makes the same calls. If the original has no
way to end at all, the answer is `GaveUp`.

## Check a rewrite rule

A rule is checked once, for all code that fits it. `A:Exp` stands for any expression, `A:int32` for one
of this type, `S:Stmt` for any statement, and `x` for a variable.

```python
from ferrule import check_rule

java = Definition.builtin("tree", language="java")
for language in (tree, java):
    rule = check_rule(language, "A:int32 * 2", "A:int32 << 1")
    print(rule.same, *([dict(rule.values)] if rule.different else []))
print(check_rule(tree, "A:int32 % 8", "A:int32 & 7", requires="A >= 0, pure(A)").same)
```

```text
False {'A at call 1': '-624616135'}
True
True
```

C doesn't say what shifting a negative number to the left gives, and Java does.

An expression can call something, change a variable or have no value, so a rule that moves, repeats or
drops one needs conditions:

| Condition | It holds if |
|---|---|
| `pure(A)` | `A` changes nothing and calls nothing |
| `total(A)` | `A` is defined |
| `ignores(A, x)`, `keeps(A, x)` | `A` doesn't read `x`, or doesn't change it |
| `goesOn(S)` | after `S` comes the next statement, so it doesn't return or leave a loop |
| `dead(x)` | nobody reads `x` afterwards |
| `x:int32` | the variable has this type |
| `A >= 0` | this is true, with the values that the parts have before |

## About every answer

Z3 comes with the package. `FERRULE_Z3` names another one. If your definition has rules with
`[simplification]`, Ferrule proves each one that an answer used. With `[simplification, trusted]` it
takes your word, and `answer.trusted` lists the rule by file and line. K's attributes `smtlib` and
`smt-hook` are read but have no effect, because Ferrule translates its own operations.

## Prove a claim

A claim in a `.k` file says where a program gets, whatever the numbers in it are. A claim about a loop
is its own invariant: after one round, the proof can use the claim itself.

```python
imp = Definition.from_k("tests/proofs/imp-loops.k")
for place, proof in imp.prove(limits=Limits(seconds=10)).items():
    print(place, type(proof).__name__)
```

```text
tests/proofs/imp-loops.k:9 Proved
tests/proofs/imp-loops.k:17 Proved
tests/proofs/imp-loops.k:23 Proved
tests/proofs/imp-loops.k:29 Proved
```

As in K, this is about every way that the rules allow, and about runs that end: a program that never
ends never gets to a wrong place. `?X` stands for a value that only exists at the end. A `GaveUp` has the
`configuration` where the proof got stuck. `[trusted]` takes your word for a claim, and each proof that
relies on it says so. The unknown values can be integers and Booleans. An unknown map, a claim about a
function and K's one-path claims are refused by name.

## Bring your own language

All of this works for a language of your own as well, if it says in Ferrule's words what a program gets and
how it ends. This is a whole one, with sums and products of two 32-bit numbers. It is in
[`examples/sums.k`](../examples/sums.k):

```k
// Sums and products of two numbers with 32 bits, such as: (x + y) * 2

requires "observe.k"

module SUMS-SYNTAX
  // With INT-SYNTAX, `+1` would be a number, and `x+1` two expressions next to each other.
  imports UNSIGNED-INT-SYNTAX

  // A program that is data has the names in `symbol(…)`.
  syntax Exp ::= "x"           [symbol(x)]
               | "y"           [symbol(y)]
               | Int
               | "(" Exp ")"   [bracket]
               > Exp "*" Exp   [left, symbol(mul)]
               > Exp "+" Exp   [left, symbol(add)]
  // What somebody can write as the condition of a rewrite rule. This language has no use for it.
  syntax Conditions ::= List{Exp, ","}
endmodule

module SUMS
  imports SUMS-SYNTAX
  imports OBSERVE

  // Ferrule gives a program its input, and looks for `returned` at the end. It also compares calls and
  // memory. This language has none, and says so.
  configuration <k> run($PGM:Exp, $INPUT:Input) </k> <calls> .List </calls> <memory> nowhere </memory>
  syntax KItem ::= run(Exp, Input)
  rule run(E, input(ListItem(X) ListItem(Y), _, _, _)) => returned(value(E, X, Y))

  syntax Bits ::= value(Exp, Bits, Bits) [function]
  rule value(x, X, _) => X
  rule value(y, _, Y) => Y
  rule value(N:Int, _, _) => bits(N, 32)
  rule value(A * B, X, Y) => value(A, X, Y) *Bits value(B, X, Y)
  rule value(A + B, X, Y) => value(A, X, Y) +Bits value(B, X, Y)

  // For questions about every input: how many bits each argument has.
  syntax List ::= parameterWidths(Exp) [function, symbol(parameterWidths)]
  rule parameterWidths(_) => ListItem(32) ListItem(32)

  // For `check_rule`: pairs of programs, with the types that they are for. One pair is enough here.
  syntax RuleCase ::= ruleCase(Exp, Exp, Map)
  syntax List ::= ruleCases(Exp, Exp, Conditions) [function, symbol(ruleCases)]
  rule ruleCases(Before, After, _) => ListItem(ruleCase(Before, After, .Map))
endmodule
```

```python
sums = Definition.from_k("examples/sums.k")
assert sums.parse("x + y * 2") == sums.term(("add", ("x",), ("mul", ("y",), 2)))
print(equivalent(sums.parse("(x + y) * 2"), sums.parse("x * 2 + y * 2")).same)
print(check_rule(sums, "x * 2", "x + x").same)
print(sums.summarize(sums.parse("x * 3 + x")).cases[0].end)
```

```text
True
True
returned(4*a0)
```

`a0` is the first argument, whatever it is. `observe.k` comes with Ferrule, so you can require it from any
folder. The comments in [that file](../definitions/observe.k) say what a language needs that has memory,
calls or loops.

The main module has the name of the file, in capitals. For another one, or if K's library has that name
already, as it has `BITS`, say `main="…"`. All modules that you can import are in
[`library.k`](../crates/ferrule-front/src/library.k). `definition.evaluate(("value", …))` computes a single
function, if its syntax has a `symbol(value)`.

If more than one rule fits, the one with the smallest `priority` is taken. Among rules with the same
priority, Ferrule takes the first in the file, and the real K may take any.

## From Rust

Every crate can be used on its own, and has an example on its front page: `cargo doc --open` shows them.
This program loads two languages. It runs a program of the first one, and checks a rewrite rule of the
second one:

```toml
[dependencies]
ferrule-check = { git = "https://github.com/alexios-angel/ferrule" }
ferrule-engine = { git = "https://github.com/alexios-angel/ferrule" }
ferrule-language = { git = "https://github.com/alexios-angel/ferrule" }
ferrule-symbolic = { git = "https://github.com/alexios-angel/ferrule" }
```

```rust,no_run
use ferrule_check::{Rule, Verdict, check_rule};
use ferrule_engine::{Input, Limits};
use ferrule_language::Language;
use ferrule_symbolic::Options;
use std::error::Error;
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    let robot = Language::load(Path::new("examples/robot.k"), None)?;
    let (engine, definition) = (&robot.engine, robot.engine.definition());
    // Terms are kept in a store, and every question can have one of its own.
    let mut store = definition.new_store();
    let program = robot.parse(&mut store, "walk", "go 3; turn; go 1", None)?;
    let start = engine.start(&mut store, program, Input::Text(""))?;
    // The last argument is asked now and then whether to stop.
    let run = engine.run(&mut store, start, u64::MAX, Limits::default(), &mut || false);
    let run = run.map_err(|stop| stop.explain(definition, &store).to_string())?;
    println!("{}", robot.show(&store, run.term));

    let sums = Language::load(Path::new("examples/sums.k"), None)?;
    let mut store = sums.engine.definition().new_store();
    let rule = sums.rule(&mut store, ["x * 2", "x + x", ""])?;
    let mut rule = Rule::new(&sums.engine, store, rule, Options::default());
    match check_rule(&mut rule, &mut || false) {
        Ok(Verdict::Same) => println!("right for every x"),
        Ok(Verdict::Different(found)) => println!("wrong: {}", found.what),
        Err(why) => println!("gave up: {}", why.reason),
    }
    Ok(())
}
```

A program can also be data. `engine.find("add")` finds a constructor or a function, and `store.app`,
`store.bits(32, …)` and `store.small_int` build terms, which `store.view` takes apart again.
`engine.evaluate` computes a single function, and `Input::Term` gives a program its input as such a term.

Z3 has to be installed for this, or named by `FERRULE_Z3`. Only the Python package brings it along.

## On the command line

```sh
ferrule run --statistics tests/k/imp/imp.k tests/k/imp/programs/sum.imp
ferrule prove tests/proofs/imp-loops.k
ferrule summarize definitions/tree.k examples/hidden.tree
```
