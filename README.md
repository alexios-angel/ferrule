# Ferrule

Gives a language's meaning as rewrite rules, in the notation of the
[K framework](https://kframework.org), and runs programs with them. It is built for decompilers, in
Rust, with Python bindings.

The name is *ferrum* (iron, for Rust) + *rule*.

**What works today:** reading `.k` files, or what K has compiled, and running programs with them, from
Python or from the command line. Two definitions come with Ferrule: Ghidra's p-code, and a syntax tree
for C, C++, Rust, Java and JavaScript. Unknown inputs, and proofs that two programs mean the same, are
not there yet.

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

On the command line:

```sh
ferrule run --statistics tests/k/imp/imp.k tests/k/imp/programs/sum.imp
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
`Problem::TooLarge`: these two must never be mixed up.

## Add a rule attribute

`crates/ferrule-front/src/attributes.rs` has a table of every attribute that a `.k` file may use, and
of the kinds of sentences where it may stand. Add a line there, and use it where the code asks for the
others. `crates/ferrule-kore/src/attributes.rs` has the same for KORE: one that changes nothing goes
into `WITHOUT_EFFECT`, and one that has a meaning into `USED`. All others are refused by name, with
file and line.

## Add a language

Write it as a `.k` file and load it with `Definition.from_k`, or give the file to the command. K's
[manual](https://kframework.org/docs/user_manual/) explains the notation. Import
`observe.k` if the language should end like the two that come with Ferrule.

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
cargo bench -p ferrule-engine
```

`tests/k/speed.py` compares Ferrule's speed with the real K's. It needs podman.

[Apache-2.0 WITH LLVM-exception](LICENSE). The definitions in `tests/k` that come from K keep
[its licence](tests/k/LICENSE).
