# Ferrule: design

How Ferrule is built, and why that way. [The guide](README.md) says how to use it.

Ferrule takes a language's syntax and meaning, written once as K rewrite rules, and gives a parser,
an interpreter, symbolic execution and a prover for it. It is built for decompilers: a decompiler
proposes readable code, and Ferrule says whether it means the same as the original.

## 1. What an answer means

| Answer | Given only when |
|---|---|
| same | a proof covers every input |
| different | Ferrule ran both programs on the input it reports, and saw the difference |
| gave up | anything else, with the reason: a limit, an unsupported feature, an "unknown" from Z3 |

"Same" has a direction. For every input where the original is defined, the proposed code must be
defined too, with the same result, the same calls in the same order with the same arguments, and the
same writes that the caller can see. If the original is never defined, that proof would be empty, so
the answer is "gave up".

A program comes with its interface: where parameters arrive, where the result goes, what a call
passes and keeps, and which registers and memory count. That is part of the question. Hints are kept
apart from it and are never trusted.

## 2. Python

Decompilers use Ferrule from Python, so the package is not a layer added at the end. It is what most
tests call.

```python
from ferrule import Definition, Different, GaveUp, Limits, Same, check_rule, equivalent

pcode = Definition.builtin("pcode")
tree = Definition.builtin("tree", language="c")

answer = equivalent(pcode.term(original), tree.term(proposed),
                    matching=hints, limits=Limits(seconds=2))
if answer.different:
    print(answer.input, answer.where)

match answer:                            # or all three at once
    case Same(assumed=facts): ...
    case Different(input=values, where=where): ...
    case GaveUp(reason=reason): ...

check_rule(tree, before, after, requires=condition)
```

A program can come in as data, piece by piece, or as text, and the three can be mixed:

```python
pcode.term(function, default=as_data)    # tuples, lists, dicts, ints, strings and bytes;
                                         # default= converts your own classes, as in json.dumps
pcode.INT_ADD(out, a, b)                 # one term, with the names from the definition
tree.parse("A:Exp * 2", "Exp")           # the language's own syntax, where A is a hole

pcode.run(function, answer.input)        # what does it give for these inputs?
pcode.summarize(block)                   # what does this block work out?
pcode.always(block, condition)           # can this condition ever be false?
pcode.values(block, target, at_most=64)  # which values can this jump target take?
```

- **Terms** are handles that never change. They can be compared, hashed, pickled and taken apart
  with `match`. Printing one shows it in the language's own syntax.
- **Answers** are plain classes. Type checkers know that only `Different` has an `input`: mypy and ty
  after either form above, pyright only after `match`. Using an answer as true or false raises
  `TypeError`, so nobody can read "gave up" as "same" by accident. Printing an answer shows the input
  and what each side did with it.
- **Errors** in a `.k` file are a kind of `SyntaxError`, so Python itself prints the file, the line
  and a marker under the mistake. Errors in data name the place, such as `function[3][2]`.
- **Threads.** Long calls release the GIL, so the standard `ThreadPoolExecutor` is enough to ask
  many questions at once. Each question has its own memory limit, Z3 included. Python without the
  GIL is supported. Ctrl-C stops a long call.
- **Editors** complete and check calls. Maturin writes the type stubs, documentation included, from
  the Rust code. PyO3 still calls that experimental, so the stubs are committed and compared in a
  test. `dir(pcode)` lists the constructors of a definition, and printing one shows its sorts.
- **Installing.** One `pip install` brings the library, the `ferrule` command and Z3, because Z3's
  own package contains the program for Linux, macOS and Windows. Three wheels for each platform
  cover Python 3.12 and later, with and without the GIL: `cp312-abi3`, `cp314-cp314t` and
  `cp315-abi3t`.

Answers, limits and errors are written in Python. Terms, definitions and all the work are in Rust. A
p-code operation with three operands takes about 1.2 µs to build from Python data, so a function of
1,000 operations is there in little more than a millisecond. Without the GIL, four threads do four
times the work of one in about 1.15 times its time.

## 3. How a question is answered

1. **Cache.** The key is the content of the whole question, limits included.
2. **Run.** Both programs run on a few inputs: edge values, then some from a fixed seed.
3. **Work out.** Both run on unknown inputs, from one meeting point to the next. Meeting points are
   the entry, each call, each loop head named by a hint, and the return. When the two sides of a
   branch come back to the same place, they become one state again, so ten `if`s in a row cost ten
   merges and not 1,024 paths. The original's side is kept for the next proposal.
4. **Normal form.** Both results are rewritten so that it no longer shows how they were computed. If
   everything that counts is the same term on both sides, the answer is "same" and Z3 is never
   asked.
5. **Z3** gets what is left. If it finds an input, both programs run on it before Ferrule says
   "different". If they agree on that input, the answer is "gave up".

A solver alone is not enough. Before Ferrule was written, three of them were given 36 questions that are
typical for decompiled code: division as gcc writes it, bit tricks, obfuscated sums, writes through two
pointers, floats.

| With 6 to 8 seconds for each question | Answered |
|---|---|
| Z3 5.5 | 25 of 36 |
| Bitwuzla 0.11.1 | 23 of 36 |
| cvc5 1.5 | 23 of 36 |
| Z3 after the three methods below, as Python prototypes | 35 of 36 |

- **Arithmetic mixed with bit operations.** `x` is `(x & y) + (x & ~y)`, and `x | y` is that plus
  `(~x & y)`. Such parts never overlap. Written in them, any mix of `+ - *` with `& | ^ ~` is an
  ordinary polynomial modulo 2^n, and equal polynomials mean equal code. Each obfuscated sum or
  product took under 1 ms. No solver answered any of them.
- **Division by a constant.** Compilers write `x / 10` as a multiplication and a shift, in three
  shapes. Whether that is right for every `x` follows from the constants alone, in about a
  microsecond. No solver could prove `x / 10`, `x / 7` or `x % 10` over bits.
- **Pointers.** Two 4-byte accesses overlap in seven ways or not at all. Ferrule takes these cases
  one at a time. In each, a read finds its bytes at once, and Z3 is asked about plain numbers. A
  swap through two pointers took 134 ms for all eight cases. With memory left to the solver, the one
  case that is right took 3.5 s in cvc5 and 5.4 s in Bitwuzla, and Z3 had no answer after 8 s.

The one still open multiplies two 64-bit numbers in 32-bit halves.

One running Z3 serves many questions, and a trivial one takes 3 to 4 ms. Its step limit decides,
because it gives the same answer every time. The time limit is only a backstop, and an answer that
it cut short is not cached. `save_queries="folder"` writes every query to a file, so that anyone can
check an answer with another solver.

## 4. Crates

A crate may use only crates above it in this table: those that it names, and those that they use.

| Crate | Holds | Uses |
|---|---|---|
| `ferrule-term` | terms, values and the store | |
| `ferrule-builtins` | one table of built-in operations: how to run it, and when it is undefined | term |
| `ferrule-kore` | a definition as data; parsing and printing KORE | term |
| `ferrule-engine` | compiling and running rules | builtins, kore |
| `ferrule-front` | `.k` files, turned into the same data | kore |
| `ferrule-language` | a language that is ready to use, from a file or from those in `definitions/` | engine, front |
| `ferrule-smt` | SMT-LIB text and the Z3 process | builtins |
| `ferrule-symbolic` | unknown inputs, merging, normal forms, the deobfuscation questions | engine, smt |
| `ferrule-check` | equivalence, rewrite rules, loops | symbolic |
| `ferrule-prove` | all-path claims with loop invariants | engine, smt |
| `ferrule-cli` | the `ferrule` command | all |
| `ferrule-py` | the Python package, with the same command in it | all |

p-code and the tree are `.k` files in `definitions/`, with the language table beside them. No crate
knows a rule of C or p-code: `ferrule-language` only packs these files, and fills in the byte order and
the like that a caller asks for. Both import one small module, `observe.k`, which names what the
checker looks for: a call, a loop head, a return and an undefined operation. A new language works
with `equivalent` once it uses that module.

Only Z3 is supported, so there is no general solver interface.

**Parsers.** The grammar of `.k` files and that of Z3's answers are written with chumsky, as small
functions that each read one construct. KORE has a plain parser on top of tokens from logos, because
its files are large: a 2.6 MB one takes 9 ms, and took 45 ms with chumsky. The syntax of a program is
only known once its definition has been read, so that is left to an Earley parser of our own.

## 5. Terms

- A term is a `u32` that points into a store. Each distinct term is stored once, so comparing two
  terms is comparing two numbers.
- Small machine values sit inside the node. Big integers, strings and bytes sit in a side table.
- A map or set is a tree whose shape depends only on its contents. Equal maps are the same term, and
  an update adds a few nodes instead of copying the map.
- A store has two layers. The lower one belongs to the definition and never changes, so threads
  share it without locks. The upper one belongs to one question or to Python. Terms built one at a
  time share a store until it is full, and a store is freed with its last term.
- A long concrete run copies its live configuration to a new store when the old one fills up.
- Because equal terms are shared, an origin can't hang on a term: the same `x + 1` may come from two
  addresses. Origins are ordinary arguments of p-code operations and tree statements. Ferrule finds
  `answer.where` by running the reported input again with a trace.

## 6. Rules

- Rules are ordered by priority and compiled into decision trees: one for the configuration and one
  for each function. A tree looks at each symbol once, however many rules mention it.
- The same trees serve known and unknown inputs. At an unknown Boolean or machine value, the run
  splits into cases, each with its condition. At any other unknown, Ferrule gives up and names the
  place.
- Two states that differ only in machine values merge into one, whose values say "if the condition
  held, this, otherwise that". This works for any language.
- A function's results are remembered within one question.
- A user's own simplification rule must be proved by Z3 or marked `trusted`. Every answer lists the
  trusted rules it used.
- Attributes have a table as well. Each is supported, has no effect on meaning (such as colours), or
  is refused by name with file and line.

**Loops are recorded.** A loop applies the same rules in every round, to configurations of the same
shape. So the engine records one round with unknown integers and strings: what the rules want to know
about them becomes a check, and what they compute becomes an operation. From then on, a round is a short
list of instructions for registers, and nothing is matched or built that the next round throws away. If
a check has another answer than before, the way from there on is recorded as well. Everything that a run
depends on is a check, so it ends in the same configuration as without recordings, after the same
number of steps. The tests compare the two on random programs.

The 33 programs in `tests/k/long` run 3 to 460 times as fast with recordings as without them, and 37
times on average. No machine code is written, and all of Ferrule is safe Rust: leaving out the bounds
checks of the inner loop was tried, and gained nothing that could be measured.

## 7. Machine values and memory

p-code needs two things that K doesn't have, so Ferrule adds them as built-ins:

- `Bits` is a value that carries its own width. In K the width is part of the sort, fixed when the
  definition is compiled, but p-code's widths come with the program. K's `MInt` uses the same code.
- `Memory` is a list of writes on top of an unknown start.

The price is that the real K can't run these two definitions. They are checked against gcc instead.

Registers, temporaries and RAM are all `Memory`, so overlapping registers simply share bytes. An
address is a base plus a known offset. Two addresses with the same base are decided at once. With
different bases, every way they can overlap is a case of its own, as in section 3. With too many
cases, Ferrule gives up. It never assumes that two addresses differ.

Within a case, two memories are compared at the places that either side wrote. Everywhere else both
still hold the same unknown bytes.

At a call, both sides must have the same target, arguments and visible memory. Then both get the
same unknown result and the same unknown memory. Which addresses can be read at all is unknown too,
but equal on both sides, so new code that touches an address the original didn't touch is not
"same".

**Facts you vouch for.** Ferrule assumes nothing by itself. A caller can state a fact by name with
`assume=[...]`, and every answer lists the facts that were stated:

- `private_frame`: pointers from outside don't point into this function's own stack frame, and a
  called function touches the frame only through an address it was given. Without this, a function
  that keeps a value on its stack and writes through a pointer can't be proved, because the pointer
  might point at that value.
- `null_unmapped`: nothing can be read or written at address 0.

## 8. The two definitions

**p-code** follows Ghidra's public reference. That leaves some results open, such as division by
zero and the smallest integer divided by -1. The program must say what its processor does there, or
Ferrule gives up when it matters. In two places the reference contradicts IEEE 754: it says that a
float overflow gives NaN, and that `FLOAT_NOTEQUAL` is false when an input is NaN. IEEE 754 says
infinity and true. Ferrule follows IEEE 754 and notes it in the definition.

**The tree** has one table, with a column per language, filled from each language's public
specification.

- In strict C, signed overflow is undefined. So a signed `a + b` is "different" from an add
  instruction, and Ferrule will show the input that overflows. A decompiler can propose unsigned
  arithmetic, or use the extra language `c-wrapv`, where signed overflow wraps as with gcc's
  `-fwrapv`.
- C's rules on aliasing by type, alignment and pointer origin are not checked. "Same" for C means
  the same when compiled with `-fno-strict-aliasing` for a machine that allows unaligned access.

## 9. Checking a rewrite rule

A hole stands for any expression or statement. Ferrule treats it as an unknown function of the state
it runs in, which gives a value, a new state, calls, jumps, and whether it was defined. The same
hole in the same state does the same thing, and nothing else is assumed. Side conditions such as "S
does not change x" are facts about these functions.

For a wrong rule, Ferrule fills the holes from a fixed list of small pieces of code: a constant, a
variable, an assignment, a call, a division by zero, an early return. It runs both sides, so
"different" comes with real code and an input. If neither the proof nor the list settles it, the
answer is "gave up".

Each language is asked on its own. For an int `A`, replacing `A * 2` by `A << 1` is right in Java.
In C it is wrong for `A = -1`, because C doesn't define shifting a negative number left.

## 10. Loops

Hints say which points match, and which variable is which register or stack slot. Ferrule also
watches its own concrete runs at those points and notes the simple relations that always held, such
as `p = base + 4 * i`. All of these are only candidates. One that can't be proved to survive a round
of both loops is dropped, and the rest must be enough for the proof. So incomplete hints can still
work, and a wrong one costs at most a "gave up".

## 11. K's features

| Are they here? | Features | Why |
|---|---|---|
| Yes | modules, syntax, priorities, associativity, tokens, lists, subsorts, casts, configuration cells, local rewrites, `requires`, rule priorities, `owise`, functions, `strict`, `seqstrict`, contexts | every definition needs them, ours included |
| Yes | macros, `anywhere`, overloads, `prefer` and `avoid`, optional and repeated cells, fresh `!X`, input and output cells over a buffer, search for every outcome | the larger test definitions use them (`prefer` is `avoid` turned round) |
| Yes | simplification rules, `concrete` and `symbolic`, the SMT attributes, all-path claims with `ensures` and `?X`, `trusted` | proofs |
| Not yet | `#fun`, `[[ ]]`, record patterns, context aliases, recursive macros, binders, K's own `Float`, `RangeMap`, arrays, one-path claims | nothing here has needed them |
| Never | `#system`, files, sockets, FFI | Ferrule never runs native code |
| Never | cryptography, reflection, Bison parsers, debugger support, LaTeX, legacy syntax | they serve other uses of K |

What isn't here is refused by name.

## 12. What is taken from earlier work

- **[KEQ][keq]** (a K-based equivalence checker, 2021): the languages are parameters, programs meet
  at matched points, and an undefined original is related to anything. It found hints more reliable
  than guessing. It gave no concrete input when a proof failed, and 179 of its 4,732 test functions
  ran out of memory in K's parser, which is why programs arrive here as data.
- **[Alive2][alive2]** (checks LLVM's rewrites, 2021): the one-way meaning of "same", checking
  definedness before results and results before memory so that the reason is readable, and not
  reporting a difference that rests on an approximation. It unrolls loops up to a bound and so can
  miss bugs. Here, an unrolled loop is never "same".
- **[arm-tv][armtv]** (checks LLVM's ARM code with Alive2, 2025; it found 45 bugs): everything that
  the calling convention doesn't promise starts out unknown, and registers that must be kept are
  checked. Memory was its bottleneck: 40% of the SPEC CPU 2017 functions ran out of 10 minutes. That
  is why pointers are settled before Z3 here.
- **[Faultless][faultless]** (compares decompiled C with C, 2026) is the closest tool. It merges
  branches and answers 90% of its questions within a second. Its paper also says that it accepts
  calls in another order, treats integers as unbounded where it can, and assumes that called
  functions leave global variables alone. Ferrule does none of these.
- **[Semantic alignment][align]** (Churchill and others, 2019): learning the relations between two
  loops from runs, then proving them.
- **[PEC][pec]** (Kundu, Tatlock and Lerner, 2009): the treatment of holes in section 9.
- **[SiMBA][simba]** (2022), built on a theorem by Zhou and others (2007): sums of bit operations
  can be compared through their truth tables. The polynomial form in section 3 takes the same idea
  on to products. The three division shapes come from Granlund and Montgomery (1994).

## 13. Tests

- **Every input.** Random pairs of small programs over 3- and 4-bit numbers are run on every
  possible input, so the truth is known. Ferrule must never say "same" for a pair that differs. This
  is the main defence against the worst bug.
- **A second solver.** Every query that led to "same" in the tests is also put to cvc5, which must
  never disagree. Ferrule itself doesn't need it.
- **Breaking the code on purpose**, for example by reading "unknown" as "proved" or dropping a side
  condition. A test has to fail each time.
- **The real K.** Its results are recorded once and committed. The larger definitions are SIMPLE and
  KOOL from K's test suite, and all three compile under a 3 GB limit. Programs with threads can end
  correctly in more than one way, so there the sets of endings are compared.
- A small definition of our own covers every built-in on edge values, since none of the three uses
  `Bytes` or machine integers. The compiled matcher is checked against a plain one that exists only
  in the tests.
- **Python.** The suite runs on Python 3.12 and 3.15, and on 3.14 without the GIL. The README's
  examples run as tests, and mypy and ty check them.
- **Is it worth it?** 118 pairs without loops were given to Ferrule, to plain random testing and to
  Ferrule without its own methods, where Z3 has to do everything. Each had 2 seconds for a pair:

  | | Wrong pairs found, of 66 | Right pairs proved, of 52 |
  |---|---|---|
  | Ferrule | 65 | 52 |
  | Random testing, about 5 million runs a second | 57 | 0 |
  | Z3 alone | 62 | 47 |

  Random testing finds ordinary mistakes at once. It missed nine, and eight of those were written to be
  rare. Ferrule missed one of them as well: it gave up on a division that goes wrong for a single
  number. The gain is the proof of "same", which testing can't give.

## 14. Left out on purpose

- **Bitwuzla**, the 2025 winner for memory questions. It can only be stopped by a clock, so the same
  question could get two answers.
- **E-graphs**, a popular way to simplify. The normal forms were enough for the questions above, and
  they always give one fixed result.
- **Proofs that another program can check**, as K has begun to write. The second solver in the tests
  covers the riskiest part for far less work.
- **A batch function and an array format for Python.** Threads and plain tuples do well enough so
  far.

## 15. Limits to expect

- Many real functions will end in "gave up". Faultless proves 43 to 51% of decompiled functions that
  are known to be right, with looser rules than ours.
- A program without a loop that repeats itself is run rule by rule, and there K's native code is faster.
  So is the first moment of every run, while its loops are recorded.
- Products of several unknowns, hashes and ciphers will often end in "gave up".
- For floats with unknown inputs, Ferrule knows only that the same operation on the same bits gives
  the same bits. Known inputs are exact.
- Threads, signals, timing and self-modifying code are outside the comparison.
- An answer is only as good as the two definitions, the engine, Z3 and the decompiler's own
  translation into terms.

## 16. Names and licences

`ferrule` is taken on PyPI (control-panel wiring) and on crates.io (a database tool, which also has
`ferrule-core`). So the Python package is called `ferrule-rewrite`, and is still imported as `ferrule`.
Neither it nor the crates have been published there.

Ferrule is Apache-2.0 WITH LLVM-exception. K and its backends are BSD 3-Clause. Ferrule is written
from K's documentation and from what its tools do. K's built-in modules, such as `INT` and `MAP`,
keep their names and operators because definitions import them, but the file is our own. IMP, SIMPLE
and KOOL keep their notices, with K's licence beside them.

[keq]: https://publish.illinois.edu/allvm-project/files/2022/01/KASAMPALIS-DISSERTATION-2021.pdf
[alive2]: https://www-old.cs.utah.edu/~regehr/alive2-pldi21.pdf
[armtv]: https://www2.cs.utah.edu/~regehr/papers/arm-tv.pdf
[faultless]: https://arxiv.org/pdf/2609.34089
[align]: https://theory.stanford.edu/~aiken/publications/papers/pldi19.pdf
[pec]: https://cseweb.ucsd.edu/~lerner/papers/pldi09-pec.html
[simba]: https://arxiv.org/pdf/2209.06335
