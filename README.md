# Ferrule

Runs programs with the rules of their language, written for the [K framework](https://kframework.org).
It is built for decompilers, in Rust, with Python bindings.

The name is *ferrum* (iron, for Rust) + *rule*.

**What works today:** loading a definition that K has compiled, and running programs with it, from
Python or from the command line. Reading `.k` files, unknown inputs and proofs that two programs mean
the same are not there yet.

## Use it from a decompiler

A program is ordinary Python data. A tuple is the name of a constructor and its arguments.

```python
from pathlib import Path

from ferrule import Definition, LimitError, Limits, Term

imp = Definition.from_kore("tests/k/imp/definition.kore")

PLUS = "_+__IMP-SYNTAX_AExp_AExp_AExp"  # K makes such names up from the syntax
term = imp.term((PLUS, "n", 1))

match term:
    case Term(name, (left, right)):
        assert (name, left.value, right.value) == (PLUS, "n", 1)
```

`run` applies rules until none fits, and `search` follows every one that fits. This program adds up
the numbers from 1 to 100:

```python
start = imp.parse_kore(Path("tests/k/imp/results/sum.imp.start.kore").read_text())
end = imp.run(start)
print(end.steps, end.finished)

(state,) = end.term.findall("<state>")
print({name.value: number.value for name, number in state.args[0].value.items()})
```

Every question can have limits. One that needs more raises an error, and is never half an answer:

```python
try:
    imp.run(start, limits=Limits(steps=10, seconds=2, memory=100 << 20))
except LimitError as error:
    print(error)
```

`default=` turns objects of your own classes into data, as in `json.dumps`. Terms can be compared,
hashed and pickled. Long calls let other Python threads go on.

The same on the command line:

```sh
ferrule run --statistics tests/k/imp/definition.kore tests/k/imp/results/sum.imp.start.kore
```

## The crates

Each uses only those above it.

| Crate | What it does |
|---|---|
| `ferrule-term` | keeps every distinct term once |
| `ferrule-builtins` | the table of built-in operations |
| `ferrule-kore` | reads and prints KORE, the text that K compiles to |
| `ferrule-engine` | compiles rules to decision trees and runs them |
| `ferrule-cli` | the `ferrule` command |
| `ferrule-py` | the Python package |

## Add a built-in operation

The files in `crates/ferrule-builtins/src` hold one table for each kind of value. Add a line with the
name of the hook, how many arguments it takes and what it does, and a case to `crates/ferrule-builtins/tests/operations.rs`.
An operation without a value says `Problem::Undefined`. One that is only too large to compute says
`Problem::TooLarge`: these two must never be mixed up.

## Add a rule attribute

`crates/ferrule-kore/src/attributes.rs` lists every attribute that is known. One that changes nothing
goes into `WITHOUT_EFFECT`. One that has a meaning goes into `USED`, and `load.rs` reads it. All
others are refused by name, with file and line.

## Add a language

For now this needs K itself. `kompile` turns a `.k` file into `definition.kore`, which
`Definition.from_kore` loads. To test it against K, add it to `LANGUAGES` in `tests/k/record.py`, as
[tests/k](tests/k/README.md) explains, and to `crates/ferrule-engine/tests/k_programs.rs`.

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
