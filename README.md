# Ferrule

Gives a language's meaning as rewrite rules, in the notation of the
[K framework](https://kframework.org), and runs programs with them. It is built for decompilers, in
Rust, with Python bindings.

The name is *ferrum* (iron, for Rust) + *rule*.

**What works today:** reading `.k` files, or what K has compiled, and running programs with them, from
Python or from the command line, asking what a program without loops does for every input, saying
whether two programs mean the same, and proving claims about programs. Loops need a hint or a claim.
Two definitions come with Ferrule: Ghidra's p-code, and a syntax tree for C, C++, Rust, Java and
JavaScript.

## Use it from a decompiler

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

This prints `returned(11p32) returned(11p32)`, where `11p32` is the number 11 in 32 bits, and then
`returned(2147483649p32) undefined("a signed overflow")`. The C that was proposed isn't the same.
`language="c-wrapv"` is C in which signed numbers wrap.

Every question can have limits. One that needs more raises an error, and is never half an answer:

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

`default=` turns objects of your own classes into data, as in `json.dumps`. Terms can be taken apart
with `match`, compared, hashed and pickled. `search` follows every rule that fits, not only the first
one. Long calls let other Python threads go on.

### Ask about every input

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

This prints:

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

### Compare two programs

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

The machine code wraps where C doesn't say what happens, so this prints:

```text
ListItem(2480615912p32) ListItem(1832948318p32)
undefined behaviour: a signed overflow
  original: ends with returned(1851545252p32) (at 0x1003)
  proposed: ends with undefined("a signed overflow")
the same
```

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

### Compare loops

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

### Check a rewrite rule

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

### About every answer

Z3 comes with the package. `FERRULE_Z3` names another one. If your definition has rules with
`[simplification]`, Ferrule proves each one that an answer used. With `[simplification, trusted]` it
takes your word, and `answer.trusted` lists the rule by file and line. K's attributes `smtlib` and
`smt-hook` are read but have no effect, because Ferrule translates its own operations.

### Prove a claim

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

## Use it on the command line

```sh
ferrule run --statistics tests/k/imp/imp.k tests/k/imp/programs/sum.imp
ferrule prove tests/proofs/imp-loops.k
```

## The crates

Each uses only those above it.

| Crate | What it does |
|---|---|
| `ferrule-term` | keeps every distinct term once |
| `ferrule-builtins` | the table of built-in operations |
| `ferrule-kore` | reads and prints KORE, the text that K compiles to |
| `ferrule-front` | reads `.k` files and programs, and turns them into the same definition as KORE |
| `ferrule-engine` | compiles rules to decision trees and runs them |
| `ferrule-smt` | talks to Z3 |
| `ferrule-symbolic` | runs programs with unknown inputs, and answers questions about them |
| `ferrule-prove` | proves the claims of a definition |
| `ferrule-check` | says whether two programs mean the same, and whether a rewrite rule is right |
| `ferrule-cli` | the `ferrule` command |
| `ferrule-py` | the Python package |

None of them knows anything about p-code or C. Those are in `definitions`:

| File | What it holds |
|---|---|
| `pcode.k` | p-code, from [Ghidra's reference](https://ghidra.re/ghidra_docs/languages/html/pcoderef.html) |
| `tree.k` | the syntax tree |
| `languages.k` | one table of what differs between the languages of the tree |
| `observe.k` | what both share: the input, the calls, and how a program can end |
| `target.k` | the byte order, the size of a pointer and the language, which `builtin` fills in |

## Add a built-in operation

The files in `crates/ferrule-builtins/src` hold one table for each kind of value. Add a line with the
name of the hook, how many arguments it takes and what it does, and a case to `crates/ferrule-builtins/tests/operations.rs`.
An operation without a value says `Problem::Undefined`. One that is only too large to compute says
`Problem::TooLarge`: these two must never be mixed up. For an unknown argument the program can't go on,
unless `crates/ferrule-symbolic/src/hooks.rs` has a line for the operation as well.

## Add a rule attribute

`crates/ferrule-front/src/attributes.rs` has a table of every attribute that a `.k` file may use, and
of the kinds of sentences where it may stand. Add a line there, and use it where the code asks for the
others. `crates/ferrule-kore/src/attributes.rs` has the same for KORE: one that changes nothing goes
into `WITHOUT_EFFECT`, and one that has a meaning into `USED`. All others are refused by name, with
file and line.

## Add a language

Write it as a `.k` file and load it with `Definition.from_k`, or give the file to the command. K's
[manual](https://kframework.org/docs/user_manual/) explains the notation. Import
`observe.k` if the language should end like the two that come with Ferrule. Its comments say what else
a language needs: `parameterWidths` for questions about every input and for `equivalent`, `stackFrame`
if its functions have a frame of their own, `enter` and `valueOf` for hints about loops, and
`ruleCases` for `check_rule`.

To add one like C, C++ or Rust to the tree, give each row of `definitions/languages.k` one more column,
and add its name to `LANGUAGES` in `crates/ferrule-py/src/builtin.rs`. Then let
`tests/compilers/record_compilers.py` record what its compiler does with the operators.

To test a definition against the real K, add it to `LANGUAGES` in `tests/k/record.py`, as
[tests/k](tests/k/README.md) explains.

## Work on it

You need [Rust](https://rustup.rs), [uv](https://docs.astral.sh/uv/) and
[pre-commit](https://pre-commit.com).

```sh
pre-commit install   # once
./check              # everything that CI checks
tests/break.py       # breaks the code on purpose, and shows whether a test notices
tests/wheel          # installs the wheel on its own and runs the examples above
cargo bench -p ferrule-engine     # steps
cargo bench -p ferrule-symbolic   # questions about every input
cargo bench -p ferrule-check      # comparisons and rules
cargo bench -p ferrule-prove      # claims
```

`tests/k/speed.py` compares Ferrule's speed with the real K's. It needs podman.

[Apache-2.0 WITH LLVM-exception](LICENSE). The definitions in `tests/k` that come from K keep
[its licence](tests/k/LICENSE).
