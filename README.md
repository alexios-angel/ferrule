<p align="center">
  <img src="docs/banner.svg" width="100%" alt="A pencil. Machine code is printed on its wood, C on its eraser, and a metal ring, a ferrule, holds the two together.">
</p>

<p align="center">
  <a href="https://github.com/alexios-angel/ferrule/actions/workflows/ci.yml"><img src="https://github.com/alexios-angel/ferrule/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <img src="https://img.shields.io/badge/Rust-1.88%2B-b7410e?logo=rust" alt="Rust 1.88 or newer">
  <img src="https://img.shields.io/badge/Python-3.12%2B-3776ab?logo=python&logoColor=white" alt="Python 3.12 or newer">
  <img src="https://img.shields.io/badge/unsafe-none-2ea043" alt="No unsafe code">
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-Apache--2.0%20WITH%20LLVM--exception-555" alt="Apache-2.0 WITH LLVM-exception"></a>
</p>

**Ferrule knows what code means.** 😎 Give it the rules of a language, and it runs programs, follows
them for *every* input at once, and proves things about them. Give it two programs, and it says
*same*, *different* with an input that shows it, or *gave up*. It never guesses.

It reads the notation of the [K framework](https://kframework.org), is written in Rust, is used from
Python or the command line, and was built for decompilers: does the readable code mean what the machine
code meant? The name is *ferrum* (iron, for Rust) + *rule*. It is also the ring that holds an eraser to
its pencil.

- **Every input, not many inputs.** *Same* is a proof. *Different* comes with an input that was run on
  both sides first.
- **Real code.** Machine code from Ghidra's p-code against C, C++, Rust, Java or JavaScript, with branches,
  memory, calls and loops.
- **Fast.** On 31 long programs it was [24 times as fast](#-how-fast-is-it) as the K framework's own
  compiled code, on average. It answers most questions in milliseconds.
- **Easy to feed.** A program is ordinary Python data: tuples, lists and dicts.

| You are | Start here |
|---|---|
| 🎲 up for a quiz | [Guess first](#-guess-first) |
| 🌱 new to all this | [Make a language in 20 lines](#-make-a-language-in-20-lines) |
| 🕵️ reading code that somebody made hard to read | [Read code that hides](#%EF%B8%8F-read-code-that-hides) |
| 🔧 writing a decompiler or an optimiser | [Use it from a decompiler](#-use-it-from-a-decompiler) |
| 🧠 here for the insides | [How it works](#-how-it-works) |

<details>
<summary>🧭 <b>New words?</b> Decompiler, p-code, Z3, undefined behaviour and others, in plain words</summary>

| Word | What it is |
|---|---|
| decompiler | a program that turns machine code back into something like C |
| [Ghidra](https://ghidra.re), p-code | a free decompiler, and the simple steps into which it breaks the machine code of any processor |
| K, a `.k` file | a notation for the meaning of a language, written as rules: *this becomes that* |
| undefined behaviour | what C leaves open, such as a sum that is too large. Anything may happen there, so good code never gets there |
| proof | an argument that covers every input. A test covers one |
| symbolic execution | running a program with "any number" in place of a number |
| [Z3](https://github.com/Z3Prover/z3) | a program that answers riddles such as "is there a number for which …?" |

</details>

> [!NOTE]
> Ferrule is young. Its tests are strict, but names may still change, and it isn't on PyPI or crates.io
> yet, only on the [releases page](https://github.com/alexios-angel/ferrule/releases).
> [What it can't do](#-what-it-cant-do) is written down as well.

## 🐞 Spot the bug

Both of these give the middle of two numbers. Java's own binary search did it the second way, and the
bug [lay there for nine years](https://research.google/blog/extra-extra-read-all-about-it-nearly-all-binary-searches-and-mergesorts-are-broken/):

```python
from ferrule import Definition, equivalent

c = Definition.builtin("tree", language="c")
clever = c.parse("uint32 middle(uint32 a, uint32 b) { return (a & b) + ((a ^ b) >> 1); }")
simple = c.parse("uint32 middle(uint32 a, uint32 b) { return (a + b) / 2; }")

answer = equivalent(clever, simple)
if answer.different:
    print(answer.input.args[0])
    print(answer.where)
```

```text
ListItem(2480615912p32) ListItem(1832948318p32)
the result
  original: ends with returned(2156782115p32)
  proposed: ends with returned(9298467p32)
```

Together these two numbers need 33 bits, and there are 32. (`p32` says so.) Ferrule ran both functions
on them before it said anything. And is this repair right?

```python
repaired = c.parse("uint32 middle(uint32 a, uint32 b) { return a / 2 + b / 2 + (a & b & 1); }")
print(equivalent(clever, repaired).same)
```

```text
True
```

That is no test with a lot of numbers. It is a proof for all 18,446,744,073,709,551,616 pairs.

## 🎲 Guess first

People and compilers do these five rewrites every day. `a` and `b` are ordinary 32-bit numbers with a
sign. Which rewrites are right for *every* number, and in which language?

```python
ideas = [
    ("int32", "a % 8", "a & 7"),
    ("int32", "a / 2", "a >> 1"),
    ("int32", "-a", "~a + 1"),
    ("bool", "a - b < 0", "a < b"),
    ("bool", "a + 1 > a", "true"),
]
languages = ("c", "c-wrapv", "rust", "java")


def function(tree, kind, body):
    return tree.parse(f"{kind} f(int32 a, int32 b) {{ return {body}; }}")


print(" " * 19 + "".join(f"{language:>11}" for language in languages))
for kind, before, after in ideas:
    print(f"{before:9} -> {after:6}", end="")
    for language in languages:
        tree = Definition.builtin("tree", language=language)
        answer = equivalent(function(tree, kind, before), function(tree, kind, after))
        print(f"{type(answer).__name__:>11}", end="")
    print()
```

<details>
<summary><b>The answers</b></summary>

```text
                             c    c-wrapv       rust       java
a % 8     -> a & 7   Different  Different  Different  Different
a / 2     -> a >> 1  Different  Different  Different  Different
-a        -> ~a + 1       Same       Same       Same       Same
a - b < 0 -> a < b        Same  Different       Same  Different
a + 1 > a -> true         Same  Different       Same  Different
```

- **`%` and `/`** round towards zero, and the versions with bits round down. Try -1.
- **`-a`** is the same as turning every bit around and adding one, in every language.
- **`a - b < 0`** is how many a Java comparator is written, and it is wrong when the difference doesn't
  fit. C leaves such a difference undefined, and Rust stops the program. So there, `a < b` changes nothing
  that worked before.
- **`a + 1 > a`** can be false in Java: add one to the largest number. gcc 13 turns it into `true` at
  `-O2`, just as it does the rewrite above it. With `-fwrapv`, which is `c-wrapv` here, it does neither.

</details>

## 🚀 Try it

The [releases page](https://github.com/alexios-angel/ferrule/releases) has packages for Linux and Windows.
Nothing has to be compiled for them:

- **Python.** Take the `.whl` file for your system and run `pip install` with its name. That brings the
  library, the `ferrule` command and Z3. `cp312-abi3` is right for every ordinary Python from 3.12 on. The
  other two are for a Python without the global interpreter lock: `cp314t` for 3.14 and `abi3t` from 3.15 on.
- **Only the command.** Unpack `ferrule-…` for your system. It runs programs by itself. For questions and
  proofs it needs [Z3](https://github.com/Z3Prover/z3/releases) on the path, or its place in `FERRULE_Z3`.

They are made for 64-bit Linux from Ubuntu 22.04 or Debian 12 on (on ARM from Ubuntu 24.04 or Debian 13 on),
and for Windows on x86-64. Windows may warn you, because the packages aren't signed. There are none for macOS
yet, so build it yourself there.

To build it yourself, you need [Rust](https://rustup.rs) and [uv](https://docs.astral.sh/uv/). The first run
compiles everything, which takes some minutes, and Z3 comes along by itself:

```sh
git clone https://github.com/alexios-angel/ferrule
cd ferrule
uv run ferrule run examples/robot.k examples/walk.robot
```

For a project of your own: `uv add git+https://github.com/alexios-angel/ferrule`.

## 🌱 Make a language in 20 lines

This file, [`examples/robot.k`](examples/robot.k), is a whole programming language. It moves a robot
along a line:

```k
// A robot on a line. Its programs are steps such as: go 3; turn; go 1

module ROBOT-SYNTAX
  imports INT-SYNTAX

  syntax Step  ::= "go" Int | "turn"
  syntax Steps ::= List{Step, ";"}
endmodule

module ROBOT
  imports ROBOT-SYNTAX
  imports INT

  // The steps that are left, where the robot stands, and which way it looks: 1 is right, -1 is left.
  configuration <k> $PGM:Steps </k> <at> 0 </at> <facing> 1 </facing>

  rule <k> go N ; Rest => Rest </k> <at> X => X +Int N *Int D </at> <facing> D </facing>
  rule <k> turn ; Rest => Rest </k> <facing> D => 0 -Int D </facing>

  // There and back again: it ends where it began, for every distance and every place.
  claim <k> go N ; turn ; go N ; turn ; .Steps => .Steps </k> <at> X </at> <facing> D </facing>
    requires D ==Int 1 orBool D ==Int -1
endmodule
```

Read `=>` as *becomes*. The first rule says: if the next step is `go N`, that step is done, and the
robot's place `X` becomes `X + N * D`. The second turns the robot around. Nothing here says how to read
or run a program, because the syntax and the rules are enough for that:

```console
$ uv run ferrule run examples/robot.k examples/walk.robot
<generatedTop>
  <k>  </k>
  <at> 2 </at>
  <facing> -1 </facing>
  <generatedCounter> 0 </generatedCounter>
</generatedTop>
```

It went 3 to the right, turned and took one step back, so it stands at 2 and looks left.

Now for what an ordinary interpreter can't do. The `claim` says that a robot which goes somewhere, turns,
goes just as far and turns again is back where it was. Nobody says how far or from where, so no number
of runs can show it. The same rules can:

```console
$ uv run ferrule prove examples/robot.k
examples/robot.k:21: proved
```

Take out the last `turn`, and Ferrule tells you what is wrong with your claim: `this can be wrong:
D ==Int (0 -Int D)`. The robot looks the other way.

K's [manual](https://kframework.org/docs/user_manual/) explains the rest of the notation. Larger
examples are [IMP](tests/k/imp/imp.k), a small language with variables and loops, and
[KOOL](tests/k/kool/kool-untyped.k), which has classes, exceptions and threads.

## 🕵️ Read code that hides

Whoever wants to waste your evening writes `a + b` like this, and puts junk behind a condition that is
never false:

```python
hidden = c.parse("uint32 f(uint32 a, uint32 b) { return (a ^ b) + 2 * (a & b); }")
print(c.summarize(hidden))

junk = c.parse("uint32 f(uint32 a) { return a * (a + 1) % 2 == 0; }")
print(c.always(junk))
```

```text
Summary(cases=(Case(when='always', end='returned(a0 + a1)', calls=(), writes={}),))
Always()
```

`summarize` says what code works out. `always` says whether a condition can ever be false. `values`
lists where a computed jump can go. All of them hold for every input, and work on machine code too.

The command asks the same questions, without any Python:

```console
$ uv run ferrule summarize definitions/tree.k examples/hidden.tree
always: returned(a0 + a1)
```

## ⚖️ One rewrite, six languages

May `A * 2` become `A << 1`? `A` stands for any expression, so each line answers for every program at
once:

```python
from ferrule import check_rule

for language in ("c", "c-wrapv", "cpp", "rust", "java", "javascript"):
    tree = Definition.builtin("tree", language=language)
    print(f"{language:10}", check_rule(tree, "A:int32 * 2", "A:int32 << 1").same)
```

```text
c          False
c-wrapv    True
cpp        True
rust       True
java       True
javascript False
```

C doesn't say what shifting a negative number gives, and C++ has since C++20. JavaScript has no
integers, so twice a number can outgrow 32 bits where a shifted one can't. Each `False` comes with an
expression and a number that show it.

## 🔧 Use it from a decompiler

A program is ordinary Python data, so nothing has to be printed and read again. This is the pencil from
the top, `lea eax, [rdi+rsi*2]; ret`, in [Ghidra's p-code](https://ghidra.re/ghidra_docs/languages/html/pcoderef.html):

```python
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

The C on the eraser is `a + b * 2`. It looks right, and it is wrong:

```python
from ferrule import Limits

proposed = "int32 f(int32 a, int32 b) { return a + b * 2; }"
for language in ("c", "c-wrapv"):
    tree = Definition.builtin("tree", language=language)
    answer = equivalent(original, tree.parse(proposed), limits=Limits(seconds=2))
    print(language, "is the same" if answer.same else answer.where)
```

```text
c undefined behaviour: a signed overflow
  original: ends with returned(1851545252p32) (at 0x1003)
  proposed: ends with undefined("a signed overflow")
c-wrapv is the same
```

The machine code wraps around where C says that anything may happen. So a decompiler has to write
unsigned arithmetic, or say that its C is for `gcc -fwrapv`.

[The guide](docs/README.md) has the rest: calls, memory and pointers, loops and hints for them,
conditions of rewrite rules, limits, claims, and what each answer promises.

## 🧠 How it works

```mermaid
flowchart LR
    k["rules in a .k file"] --> front["read and<br>type-checked"]
    kore["KORE from<br>the real K"] --> trees
    front --> trees["decision trees"]
    trees --> run["run<br>one input"]
    trees --> every["follow<br>every input"]
    every --> normal["normal forms"]
    normal --> z3["Z3,<br>if still open"]
    normal --> answer(["same · different · gave up"])
    z3 --> answer
    run -- "tries each input<br>before it is reported" --> answer
```

- **Terms are stored once.** Comparing two of them is comparing two numbers, and a map is changed by
  adding a few nodes.
- **Rules become decision trees** that look at each symbol once, however many rules there are. The same
  trees serve known and unknown inputs.
- **Loops are recorded.** The first rounds run rule by rule. After that, Ferrule replays what a round
  worked out as a short list of register instructions. It writes no machine code and has no `unsafe`.
- **Branches join again,** so ten `if`s in a row are ten joins and not 1,024 paths.
- **Z3 comes last.** Sums mixed with bit operations become polynomials, a multiplication that stands
  for a division is checked by its constants alone, and pointers are settled case by case. Much of what
  is typical for compiled code never gets to a solver, and for some of it no solver had an answer.
- **"Same" has a direction.** Where the original is defined, the new code has to be too, with the same
  result, the same calls and the same bytes in memory. Undefined behaviour in the original excuses
  everything.

[The design](docs/design.md) gives the reasons, and says what comes from [KEQ][keq], [Alive2][alive2]
and others.

[keq]: https://publish.illinois.edu/allvm-project/files/2022/01/KASAMPALIS-DISSERTATION-2021.pdf
[alive2]: https://www-old.cs.utah.edu/~regehr/alive2-pldi21.pdf

### Can't I just test it?

You should. Testing finds ordinary mistakes at once. But it can never say *same*, and a mistake that needs
one certain input gets past it. For 118 pairs of small functions, with 2 seconds for each pair:

| | Wrong pairs found, of 66 | Right pairs proved, of 52 |
|---|---:|---:|
| Random testing, about 5 million runs a second | 57 | 0 |
| Z3 alone | 62 | 47 |
| **Ferrule** | **65** | **52** |

The pairs are our own. Testing missed nine, and eight of those were written to be rare. Ferrule missed one
as well, a division that goes wrong for a single number: it gave up there.

### Why believe it?

A wrong "same" would be the worst bug here, so most tests look for one:

- Thousands of random pairs of programs over 3- and 4-bit numbers run on *every* input, so the truth is
  known. No wrong "same" was found.
- cvc5 gets the questions that Z3 settled, and has never disagreed.
- All 67 programs of three languages end like in the real K, at the same step.
- 55 small functions, compiled by gcc, are compared with their own C.
- Floats with 16, 32, 64, 80 and 128 bits agree with the processor or with [MPFR](https://www.mpfr.org),
  bit by bit.
- `tests/break.py` breaks Ferrule's code in 97 places, one at a time. A test notices each one.

## ⚡ How fast is it?

Against the real K, with its rules compiled to machine code by its LLVM backend at `-O2`, on the same
computer, from the same first configuration to the same last one:

| Program | Steps | K 7.1.337 | Ferrule | |
|---|---:|---:|---:|---:|
| `counter.kool`: a loop that calls an object | 188,144 | 4.81 s | 0.015 s | **320×** |
| `sum.imp`: adds up numbers | 35,000,019 | 1.80 s | 0.020 s | **89×** |
| `matrix-long.simple`: multiplies matrices | 19,035,128 | 19.26 s | 0.46 s | **42×** |
| `digits.imp`: divides without a division | 265,578,479 | 10.15 s | 0.30 s | **34×** |
| `queens-long.simple`: puts queens on a chessboard | 6,058,352 | 8.01 s | 0.24 s | **33×** |
| `hanoi.simple`: moves a tower | 1,060,893 | 0.92 s | 0.15 s | **5.9×** |
| `words.simple`: puts texts together | 232,176 | 0.11 s | 0.020 s | **5.6×** |
| `throw-long.simple`: 200,000 exceptions | 17,600,067 | no end after 100 s | 1.09 s | |

These are the best and the worst, and some between them. [All of them](tests/k/long) together were 24
times as fast (the geometric mean of 31, without the two that K didn't finish).

That is what recorded loops are good for. Something that never repeats runs rule by rule, at 1 to 7
million steps a second, and there K's machine code can be up to seven times as fast.

A question takes milliseconds, so a decompiler can ask thousands:

| Question | Time |
|---|---|
| Different for most inputs | 0.9 ms |
| Same, by arithmetic alone | 1.5 ms |
| Is this rewrite rule right? | 5 ms |
| Different for a single input | 5 ms |
| Same, with the help of Z3 | 32 ms |
| Same, with a loop | 80 ms |

## 🧱 What it can't do

Many real functions will end in *gave up*. You will meet these reasons first:

- **Loops** need a hint that says where both programs are in the same round, and the rounds have to fit
  together. A proof that needs a bound on a sum or a product isn't found.
- **Floats** with unknown inputs are the same only if both sides do the same operations on them.
- **Products** of several unknown numbers, hashes and ciphers are too hard for Z3 as well.
- **Threads, signals, timing and code that changes itself** are outside of the comparison.
- **p-code** was tested with what gcc makes, translated by a script of ours, and not yet with what
  Ghidra writes.
- **K's features** aren't all here. One that is missing is refused by name, with file and line, and
  never ignored.

An answer is only as good as the rules of the two languages, Ferrule itself, Z3, and the decompiler's own
translation into p-code.

## 🔩 Teach it something new

The crates, each of which uses only those above it:

| Crate | What it does |
|---|---|
| `ferrule-term` | keeps every distinct term once |
| `ferrule-builtins` | the table of built-in operations |
| `ferrule-kore` | reads and prints KORE, the text that K compiles to |
| `ferrule-front` | reads `.k` files and programs, and turns them into the same definition as KORE |
| `ferrule-engine` | compiles rules to decision trees and runs them |
| `ferrule-language` | makes a language ready to use: loads it, compiles it, and reads and prints programs |
| `ferrule-smt` | talks to Z3 |
| `ferrule-symbolic` | runs programs with unknown inputs, and answers questions about them |
| `ferrule-prove` | proves the claims of a definition |
| `ferrule-check` | says whether two programs mean the same, and whether a rewrite rule is right |
| `ferrule-cli` | the `ferrule` command |
| `ferrule-py` | the Python package |

None of them knows a rule of p-code or C. Those are in `definitions`:

| File | What it holds |
|---|---|
| `pcode.k` | p-code, from Ghidra's reference |
| `tree.k` | the syntax tree for C, C++, Rust, Java and JavaScript, and its rewrite rules, on top of: |
| `tree-syntax.k` | what a program looks like |
| `tree-values.k` | what conversions and operators give |
| `tree-programs.k` | how statements, expressions and calls run |
| `languages.k` | one table of what differs between them |
| `observe.k` | what p-code and the tree share: the input, the calls, and how a program can end |
| `target.k` | the byte order, the size of a pointer and the language, which `builtin` fills in |

### Add a built-in operation

The files in `crates/ferrule-builtins/src` hold one table for each kind of value. Add a line with the
name of the hook, how many arguments it takes and what it does, and a case to `crates/ferrule-builtins/tests/operations.rs`.
`call.rs` reads the arguments: `int` takes a number of any size, `place` and `length` only one that can be
the place of something or its length. An operation without a value says `Problem::Undefined`. One that is
only too large to compute says `Problem::TooLarge`: these two must never be mixed up. Expect any argument,
also a machine integer with no bits, whose only value is 0.

From then on, every `.k` file can use it, with `hook(BITS.name)` behind the syntax. It only belongs in
`crates/ferrule-front/src/library.k` if everybody who imports that module should have it. A question
about unknown inputs tries each value that they can have there, and gives up if there are more than 64. To
do without that, add a line to `meaning` in `crates/ferrule-symbolic/src/hooks/operations.rs` that says what
the operation is for the solver. If it has a result for all numbers, its name in `ALWAYS_DEFINED` in
`hooks/tables.rs` is enough: then the same arguments give the same result, and nothing else is known about it.

### Add a rule attribute

`crates/ferrule-front/src/attributes.rs` has a table of every attribute that a `.k` file may use, and
of the kinds of sentences where it may stand. Any other is refused by name, with file and line. Add a
line there, and give the attribute its meaning beside the others of its kind:

| It belongs to | File in `crates/ferrule-front/src` |
|---|---|
| a rule, a claim or a context | `compile/rules.rs` |
| a production or a sort | `language/declare.rs` |
| a cell | `cells.rs` |

That is all for an attribute that is used up while a file is read, such as one that stands for more
rules. If the engine or a proof has to know it, it also goes through KORE: `attributes` in `emit.rs`
writes it, and `crates/ferrule-kore/src/attributes.rs` has to know it. There, one with a meaning belongs
in `USED`, and one that changes nothing in `WITHOUT_EFFECT`.

`crates/ferrule-front/tests/definitions.rs` is the place for its test, and for what is refused. If K doesn't
have the attribute, say in [the guide](docs/README.md#bring-your-own-language) what it does.

### Add a question

What a program does for every input is asked in four places:

1. A method of `Asked` in `crates/ferrule-symbolic/src/ask.rs` works out the answer. It says
   `Err(GaveUp)` whenever it isn't sure, and it runs the program on every input that it reports.
2. A method of `Definition` in `crates/ferrule-py/src/definition.rs` asks it from Python, with `ask`,
   which also remembers the answer.
3. `uv run maturin generate-stubs --out python` then writes `python/ferrule/_native.pyi` for editors.
4. `Question` in `crates/ferrule-cli/src/questions.rs` is what the command can be asked.

`always` is a short one to start from. A question that is answered by yes, or by no and an input, can use
its answers as well: `Always` in Rust, and `Always` and `NotAlways` in Python. The classes for Python are in
`python/ferrule/_answers.py`. A program that does something without a meaning in the definition, or that
Ferrule doesn't support, is a reason to give up.

The tests of `always` show where those of a question belong: `crates/ferrule-symbolic/tests/questions.rs`,
`crates/ferrule-cli/tests/command.rs` and `tests/python/test_unknown.py`. `tests/python/test_every_input.py`
compares answers with every possible input. `tests/breaks.toml` quotes lines of the code, so change a line
there too if you change it here.

### Add a language

Write it as a `.k` file and load it with `Definition.from_k`, or give the file to the command. K's
[manual](https://kframework.org/docs/user_manual/) explains the notation. That is all it takes to run
programs. For questions about every input, `equivalent` and `check_rule`, the language also has to say in
the words of `definitions/observe.k` what a program gets and how it ends.
[The guide](docs/README.md#bring-your-own-language) has a whole one that does.

To add one like C, C++ or Rust to the tree, give each row of `definitions/languages.k` one more column. Put
it last, because `tests/breaks.toml` quotes the start of some rows. `row` above the table and the rules for
`column` below it need one more place as well, and the new rule there has the name for `language=`. What a
word such as `"masked"` does is where `tree-values.k` or `tree-programs.k` asks `says(…)` for its row. Only
JavaScript has rules of its own there, because all its numbers are floats.

Nothing else needs the name, but `crates/ferrule-language/tests/language.rs` quotes the list of them. What is
special about the language belongs in `test_what_differs` in `tests/python/test_definitions.py`, and a rewrite
rule that is right in it in `RIGHT` in `crates/ferrule-check/tests/rules.rs`.

To compare the operators with a real compiler, give `tests/compilers/record_compilers.py` a function in
`RECORDERS` for it, and name the language in `tests/compilers/cases.py` and in `LANGUAGES` in
`tests/python/test_compilers.py`.

To test a definition against the real K, add it to `LANGUAGES` in `tests/k/record.py`, as
[tests/k](tests/k/README.md) explains.

## 🛠️ Work on it

You need [Rust](https://rustup.rs), [uv](https://docs.astral.sh/uv/) and
[pre-commit](https://pre-commit.com).

```sh
pre-commit install   # once
./check              # everything that CI checks
tests/break.py       # breaks the code on purpose, and shows whether a test notices
tests/wheel          # installs the wheel on its own and runs the examples above
tests/score.py       # says how easy all this is to maintain, out of 100 points
cargo bench -p ferrule-engine     # steps
cargo bench -p ferrule-symbolic   # questions about every input
cargo bench -p ferrule-check      # comparisons and rules
cargo bench -p ferrule-prove      # claims
```

To make a release, raise the version in `Cargo.toml` and push a tag such as `v0.1.0`. Then
`.github/workflows/release.yml` builds and tries the packages for each platform. The text of the tag
becomes the text of the release.

`tests/k/speed.py` compares Ferrule's speed with the real K's. It needs podman.

Whenever something has changed, `uv run` compiles the Python package with every optimisation, which takes
minutes. This is quicker while you try things out:

```sh
uv sync --no-install-project                             # once
uv run --no-sync maturin develop --uv                    # after each change in Rust or in definitions/
uv run --no-sync pytest tests/python/test_questions.py   # whatever you want to run
uv run --no-sync cargo test -p ferrule-check             # Z3 comes with the Python packages
cargo run -p ferrule-cli -- run my.k my.program          # the command, without Python
```

## 📜 Licence and thanks

[Apache-2.0 WITH LLVM-exception](LICENSE). Ferrule stands on the ideas and the documentation of the
[K framework](https://kframework.org), and is no part of it. It was written from what K's documents say
and what K does. The definitions in `tests/k` that come from K keep [its licence](tests/k/LICENSE).
