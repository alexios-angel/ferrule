# What the real K does

The files here say what K 7.1.337 does with some definitions and programs. Ferrule's tests compare
their own results with them, so they don't need K.

| Folder | What it is |
|---|---|
| `imp` | IMP, a small imperative language from K's tutorial |
| `simple` | SIMPLE, a larger one with functions, exceptions, arrays and threads |
| `kool` | KOOL, which adds classes and objects to SIMPLE |
| `builtins` | our own definition, which only imports K's built-in operations |
| `features` | our own definition, which uses what the others don't |

Each folder has

- a `.k` file, the definition,
- `programs/`, with the standard input of `NAME` in `NAME.in`,
- `definition.kore`, what K's compiler makes of the definition,
- `results.txt`, one line for each program: how many steps it takes, whether it has ended after
  them, how far K's search went, and how many ends it found,
- `results/`, with the configurations of each program, one on each line.

| File in `results/` | What it holds |
|---|---|
| `NAME.start.kore` | the first configuration |
| `NAME.end.kore` | the last one, or the one after 1,000 steps if the program doesn't end |
| `NAME.ends.kore` | every one in which K's search ends |
| `NAME.way.kore` | every 25th on K's way to the end, for programs with too many ways to try all |

If the limit of a search isn't `all`, the search was stopped after it had gone on from this many
configurations, the nearest first. The ends are then those that it had reached.

`builtins` has no programs. Instead, each line of its `results.txt` has an operation applied to some
edge values, a tab, and what K gives for it. The cases come from `operations.py`. A call that takes K
more than a second is left out, so a few lines can come and go when this is recorded again.

IMP, SIMPLE and KOOL come from [K's repository](https://github.com/runtimeverification/k). Its
tutorial has them inside Markdown files. Here they are plain `.k` files, with K's notices, under the
licence in [LICENSE](LICENSE). The numbers in `matrix.simple.in` have one space between them, because
K can't read two in a row when its input is given at once.

## Comparing the speed

    ./speed.py FOLDER [PROGRAM...]

This runs the programs in `long`, or only those that are named, in K's own compiled code and in Ferrule.
K compiles its rules with `-O2`, the fastest it offers. Both start with the same configuration, and have
to end in the same one after the same number of steps. The time is the shortest of three runs, without
what it takes to load the definition. What K compiles stays in `FOLDER`, and the first run takes several
minutes for that. Ferrule has to be there already: `cargo build --release`.

The programs were written for this, to have loops, calls, arrays, strings, lists, objects and
exceptions. `collatz.imp` and `primes.imp` are K's own samples with larger numbers, so K's licence covers
them.

## Recording again

    podman pull docker.io/runtimeverificationinc/kframework-k:ubuntu-noble-7.1.337
    ./record.py

K runs in a rootless container with 3 GB of memory and without a network. `--build FOLDER` keeps what
K's compiler makes, so that it can be used again.
