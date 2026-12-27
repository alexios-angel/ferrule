#!/usr/bin/env -S uv run --no-project
"""Record what the real K does with the test programs, so that the tests don't need K.

Run without arguments, it starts itself again in a rootless podman container that has no network and
3 GB of memory. It needs K's image once: podman pull docker.io/IMAGE. The notes in this folder say
what each file that it writes is for.
"""

import argparse
import re
import subprocess
import time
from collections.abc import Iterable
from concurrent.futures import ThreadPoolExecutor
from functools import partial
from pathlib import Path

from operations import WIDTHS, terms

IMAGE = "docker.io/runtimeverificationinc/kframework-k:ubuntu-noble-7.1.337"
HERE = Path(__file__).resolve().parent
BUILD = Path("/tmp/build")

# The definition, its main module, and how K names a program.
LANGUAGES = {
    "imp": ("imp.k", "IMP", ".imp"),
    "simple": ("simple-untyped.k", "SIMPLE-UNTYPED", ".simple"),
    "kool": ("kool-untyped.k", "KOOL-UNTYPED", ".kool"),
    "features": ("features.k", "FEATURES", ".feat"),
    "builtins": ("builtins.k", "BUILTINS", ""),
}

# A program that doesn't end is stopped after this many steps.
STEPS = 1000
# A search that doesn't end is stopped once it has gone on from this many configurations. If the
# program has threads, its way is recorded as well, every PATH_STEPS steps: only that tells which
# threads K has picked.
SEARCH_DEPTH = 40
PATH_STEPS = 25
RUN_SECONDS = 20
SEARCH_SECONDS = 90
TERM_SECONDS = 1


def run(*command: object, seconds: float | None = None, stdin: bytes | None = None) -> bytes | None:
    """Run a command and return what it printed, or None if it failed or took too long."""
    words = [str(part) for part in command]
    try:
        done = subprocess.run(words, check=False, capture_output=True, timeout=seconds, input=stdin)
    except subprocess.TimeoutExpired:
        return None
    return done.stdout if done.returncode == 0 else None


def compile_module(name: str, module: str, product: str) -> Path:
    """Compile a module as far as `product`, and return the folder that K has written it to."""
    source, main, _ = LANGUAGES[name]
    folder = BUILD / f"{module.lower()}-kompiled"
    if (folder / product).exists():
        return folder
    command = ["kompile", source, "--main-module", module, "--syntax-module", f"{main}-SYNTAX"]
    command += ["--backend", "llvm", "-O1", "--output-definition", str(folder)]
    command += {"search": ["--enable-search"], "definition.kore": ["--no-llvm-kompile"]}.get(
        product, []
    )
    done = subprocess.run(command, check=False, cwd=HERE / name, capture_output=True)
    if done.returncode:
        raise SystemExit(done.stderr.decode())
    print(f"{module}: compiled", flush=True)
    return folder


def compile_language(name: str, product: str) -> Path:
    """Compile the main module of a definition, and keep its KORE."""
    folder = compile_module(name, LANGUAGES[name][1], product)
    (HERE / name / "definition.kore").write_bytes((folder / "definition.kore").read_bytes())
    return folder


def interpret(tool: Path, start: Path, depth: int, seconds: float, *options: str) -> str | None:
    """Run K's compiled interpreter or search. It appends to its output, so that starts out new."""
    out = start.with_suffix(f".{tool.name}.out")
    out.unlink(missing_ok=True)
    if run(tool, start, depth, out, *options, seconds=seconds) is None:
        return None
    return out.read_text()


def first_configuration(name: str, folder: Path, program: Path) -> Path:
    """Let K parse a program, and put it into the first configuration."""
    given = Path(f"{program}.in")
    stdin = given.read_bytes() if given.exists() else b""
    krun = ["krun", "--definition", folder, program, "--io", "off", "--output", "kore"]
    text = run(*krun, "--depth", 0, stdin=stdin)
    if text is None:
        raise SystemExit(f"{program} can't be parsed")
    start = BUILD / name / f"{program.name}.kore"
    start.parent.mkdir(exist_ok=True)
    start.write_bytes(text)
    return start


def go(folder: Path, start: Path, depth: int, *options: str) -> str:
    """Run a program for some steps, which has to work."""
    text = interpret(folder / "interpreter", start, depth, RUN_SECONDS, *options)
    if text is None:
        raise SystemExit(f"K can't run {start.stem}")
    return text


def last_configuration(folder: Path, start: Path) -> tuple[str, str, str]:
    """Run a program to its end, or for some steps if it has none."""
    ended = "yes"
    text = interpret(folder / "interpreter", start, -1, RUN_SECONDS, "--statistics")
    if text is None:
        ended = "no"
        text = go(folder, start, STEPS, "--statistics")
    steps, end = text.split("\n", 1)
    return steps, ended, end


def way(folder: Path, start: Path, steps: int) -> list[str]:
    """Some of the configurations between the first one and the last."""
    return [go(folder, start, depth) for depth in range(PATH_STEPS, steps, PATH_STEPS)]


def configurations(text: str) -> list[str]:
    """The configurations in what a search prints: \\or{SORT}(FIRST,SECOND,...), or only one."""
    top = "Lbl'-LT-'generatedTop'-GT-'{}("
    if text.startswith("\\or{"):
        text = text[text.index(top) : -1]
    first, *others = text.split(f",{top}")
    found = [first, *(top + other for other in others)]
    assert len(found) == text.count(top), "K has changed its output"
    return found


def every_end(folder: Path, start: Path) -> tuple[str, list[str]]:
    """Every configuration in which a program can end, or that it can reach in some steps."""
    limit = str(SEARCH_DEPTH)
    for depth, name in ((-1, "all"), (SEARCH_DEPTH, limit)):
        text = interpret(folder / "search", start, depth, SEARCH_SECONDS)
        if text is not None:
            return name, configurations(text.strip())
    return limit, []


def write_result(name: str, file: str, configurations: Iterable[str]) -> None:
    results = HERE / name / "results"
    results.mkdir(exist_ok=True)
    (results / f"{file}.kore").write_text("".join(f"{one.strip()}\n" for one in configurations))


def record_program(name: str, folder: Path, program: Path) -> str:
    """Run one program, from its start to every end."""
    start = first_configuration(name, folder, program)
    steps, ended, end = last_configuration(folder, start)
    depth, ends = every_end(folder, start)
    write_result(name, f"{program.name}.start", [start.read_text()])
    write_result(name, f"{program.name}.end", [end])
    write_result(name, f"{program.name}.ends", ends)
    if depth != "all" and "spawn" in program.read_text():
        write_result(name, f"{program.name}.way", way(folder, start, int(steps)))
    facts = f"{program.name} {steps} {ended} {depth} {len(ends) or 'unknown'}"
    print(f"{name}: {facts}", flush=True)
    return facts


def record_language(name: str) -> None:
    folder = compile_language(name, "search")
    suffix = LANGUAGES[name][2]
    programs = sorted((HERE / name / "programs").glob(f"*{suffix}"))
    with ThreadPoolExecutor(3) as pool:
        facts = list(pool.map(lambda program: record_program(name, folder, program), programs))
    head = "# program, steps, whether it ended after them, limit of the search, ends that it found"
    (HERE / name / "results.txt").write_text("\n".join([head, *facts, ""]))


def evaluate(interpreter: Path, start: Path, item: str) -> str | None:
    """The value of a term in KORE, or nothing if K needs too long for it."""
    counter = "Lbl'-LT-'generatedCounter'-GT-'{}(\\dv{SortInt{}}(\"0\"))"
    k = f"Lbl'-LT-'k'-GT-'{{}}(kseq{{}}({item},dotk{{}}()))"
    start.write_text(f"Lbl'-LT-'generatedTop'-GT-'{{}}({k},{counter})")
    began = time.monotonic()
    end = interpret(interpreter, start, 0, TERM_SECONDS)
    if end is None and time.monotonic() - began > TERM_SECONDS:
        return None  # such as 3 to the power of 2^63, which says nothing about K
    pattern = r".*?'k'-GT-'\{\}\(kseq\{\}\((.*),dotk\{\}\(\)\)\),Lbl.*"
    found = re.fullmatch(pattern, end or "", re.DOTALL)
    return found[1] if found else "undefined"


def record_operation(
    pool: ThreadPoolExecutor, interpreter: Path, call: str, items: list[str]
) -> list[str]:
    """What K gives for each application of an operation, one on each line."""
    starts = [BUILD / "builtins" / f"{index}.kore" for index in range(len(items))]
    values = list(pool.map(partial(evaluate, interpreter), starts, items))
    if set(values) <= {None, "undefined"}:
        return [f"# K can't compute {call}\n"]
    pairs = zip(items, values, strict=True)
    return [f"{item}\t{value}\n" for item, value in pairs if value is not None]


def record_operations() -> None:
    """Evaluate each term in a process of its own, because K stops on an undefined one."""
    definition = (compile_language("builtins", "definition.kore") / "definition.kore").read_text()
    tools = [compile_module("builtins", f"WIDTH-{width}", "interpreter") for width in WIDTHS]
    (BUILD / "builtins").mkdir(exist_ok=True)
    lines: list[str] = []
    with ThreadPoolExecutor(4) as pool:
        for call, items in terms(definition):
            width = re.search(r"\{Sort(\d+)\{", call)
            folder = tools[WIDTHS.index(int(width[1])) if width else 0]
            lines += record_operation(pool, folder / "interpreter", call, items)
    (HERE / "builtins" / "results.txt").write_text("".join(lines))
    results = [line for line in lines if not line.startswith("#")]
    undefined = sum(line.endswith("\tundefined\n") for line in results)
    print(f"builtins: {len(results)} terms, {undefined} of them undefined")


def start_container(names: list[str], build: Path | None) -> int:
    """Run this script again where K is."""
    command = ["podman", "run", "--rm", "--network=none", "--memory=3g", "--memory-swap=3g"]
    # A crash would dump 1 TB of reserved memory. The kernel skips the dump when the limit is 1.
    command += ["--ulimit", "core=1:1", "-v", f"{HERE}:/work"]
    if build:
        build.mkdir(parents=True, exist_ok=True)
        command += ["-v", f"{build.resolve()}:{BUILD}"]
    command += [IMAGE, "python3", "-B", "/work/record.py", "--inside", *names]
    return subprocess.run(command, check=False).returncode


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("names", nargs="*", default=list(LANGUAGES), help="what to record")
    parser.add_argument("--build", type=Path, help="a folder that keeps K's compiled definitions")
    parser.add_argument("--inside", action="store_true", help="this is the container")
    options = parser.parse_args()
    if not options.inside:
        raise SystemExit(start_container(options.names, options.build))
    BUILD.mkdir(exist_ok=True)
    for name in options.names:
        if name == "builtins":
            record_operations()
        else:
            record_language(name)


if __name__ == "__main__":
    main()
