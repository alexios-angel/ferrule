#!/usr/bin/env -S uv run --no-project
"""Says how easy Ferrule is to maintain and to extend, as a score out of 100.

    tests/score.py                    everything, which takes about twenty minutes
    tests/score.py functions files    only these parts

It is about the Rust and the Python that Ferrule is made of, without its tests. Each part has a
value that gives all of its points and one that gives none. In between, the points fall evenly.
Under each part is what costs points.
"""

import argparse
import csv
import itertools
import json
import os
import re
import shlex
import shutil
import subprocess
import tomllib
from collections import Counter, defaultdict
from collections.abc import Callable, Iterable, Iterator
from dataclasses import dataclass, field
from functools import cache
from graphlib import CycleError, TopologicalSorter
from pathlib import Path
from typing import Any

from repository import ROOT, copy_to

# The tools give real paths, and the folder for what is built can be a link.
WORK = (ROOT / "target").resolve() / "score"
# A copy of the repository, and one of only the code that counts, without the tests in it.
TREE = WORK / "tree"
CODE = WORK / "code"

# What does the measuring. The versions are fixed, so that the same code always gets the same score.
UVX = ["uvx", "--python", "3.13"]
LIZARD = [*UVX, "lizard@1.26.2", "-Ecognitive", "--csv"]
JSCPD = [*UVX, "jscpd@5.4.4", "--reporters", "json"]
STYLE = "git+https://github.com/alexios-angel/kernel-style-hooks@v1.1.0"
CODE_STYLE = [*UVX, "--from", STYLE, "kernel-code-style", "check"]
COVERAGE = "coverage==7.18.0"
CARGO_TOOLS = ["cargo-llvm-cov@0.9.4", "cargo-modules@0.28.0"]
LLVM_COV = [str(WORK / "bin/cargo-llvm-cov"), "llvm-cov"]
CARGO_MODULES = [str(WORK / "bin/cargo-modules"), "dependencies", "--lib", "--no-externs"]
ONLY_MODULES = ["--no-sysroot", "--no-fns", "--no-traits", "--no-types", "--no-owns"]
# Runs something with the versions of uv.lock.
IN_PROJECT = ["uv", "run", "--locked", "--no-sync"]

IS_TEST = re.compile(r"(^|/)(tests|benches)/|tests\.rs$")
# By convention, the tests in a file of Rust are at its end.
INNER_TESTS = "\n#[cfg(test)]\nmod tests {\n"
FILE_LINES = 500
COMPLEXITY = 15
# The other checks of the code style aren't about functions.
FUNCTION_CHECKS = {"long-function", "deep-indentation", "many-locals"}
LANGUAGE = re.compile(
    r"(?i:\b(p-?code|ghidra|cpp|java|javascript|imp|kool)\b)|\bC\b|\bRust\b|\bSIMPLE\b"
)


@dataclass
class Result:
    """The points of a part, what they are for, and what costs the others."""

    points: float
    summary: str
    costs: list[str] = field(default_factory=list)


def between(share: float, full: float, none: float, worth: float) -> float:
    """The points for a share, if one value gives all of them and another one none."""
    return worth * min(1.0, max(0.0, (share - none) / (full - none)))


def run(
    command: list[str],
    folder: Path = TREE,
    env: dict[str, str] | None = None,
    may_fail: bool = False,
) -> str:
    """Runs a program, and gives what it prints."""
    all_of_it = os.environ | {"UV_PROJECT_ENVIRONMENT": str(WORK / "venv")} | (env or {})
    done = subprocess.run(command, cwd=folder, env=all_of_it, stdout=subprocess.PIPE, text=True)
    # Something that looks for faults may end like this when it finds one, but then it says which.
    if done.returncode and not (may_fail and done.stdout):
        raise SystemExit(f"exit code {done.returncode}: {shlex.join(command)}")
    return done.stdout


@cache
def install_cargo_tools() -> None:
    """Builds the tools that cargo has to build, unless they are there already."""
    run(["cargo", "install", "--locked", "--quiet", "--root", str(WORK), *CARGO_TOOLS], ROOT)
    run(["rustup", "component", "add", "llvm-tools"])


@cache
def settings() -> dict[str, str]:
    """What to set so that code counts which of its lines run."""
    install_cargo_tools()
    folder = {"CARGO_TARGET_DIR": str(WORK / "cargo")}
    printed = run([*LLVM_COV, "show-env", "--sh"], env=folder)
    exported = [shlex.split(line)[1].partition("=") for line in printed.splitlines()]
    return folder | {name: value for name, _, value in exported}


def build(command: list[str], may_fail: bool = False) -> str:
    """Runs something that builds code in the copy. All of it counts lines, so that nothing has to
    be built twice."""
    return run(command, env=settings(), may_fail=may_fail)


@cache
def build_package() -> None:
    """Puts the Python package of the copy into an environment of its own."""
    run(["uv", "sync", "--locked", "--quiet", "--no-install-project"])
    build([*IN_PROJECT, "maturin", "develop", "--uv", "--quiet", "--locked"])


@cache
def packages() -> list[dict[str, Any]]:
    """What cargo knows about every crate."""
    metadata = run(["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"])
    found: list[dict[str, Any]] = json.loads(metadata)["packages"]
    return found


def copy_code() -> None:
    """Gets a folder with only the code that counts, so without the settings of any tool either."""
    shutil.rmtree(CODE, ignore_errors=True)
    for source in [*TREE.glob("crates/**/*.rs"), *TREE.glob("python/**/*.py")]:
        name = source.relative_to(TREE)
        if not IS_TEST.search(str(name)):
            (CODE / name).parent.mkdir(parents=True, exist_ok=True)
            (CODE / name).write_text(source.read_text().split(INNER_TESTS)[0])


def code_lines() -> dict[str, list[str]]:
    """The lines of each file that counts."""
    paths = sorted(path for path in CODE.rglob("*.*") if path.suffix in (".rs", ".py"))
    return {str(path.relative_to(CODE)): path.read_text().splitlines() for path in paths}


# Functions


def complex_functions(names: list[str]) -> dict[str, list[str]]:
    """Every function by its place, with what is wrong with it if it is hard to understand."""
    found = {}
    for row in csv.reader(run([*LIZARD, *names], CODE).splitlines()):
        file, name, line, complexity = row[6], row[7], row[9], int(row[11])
        reason = [f"{name}: cognitive complexity {complexity}"] if complexity > COMPLEXITY else []
        found[f"{file}:{line}"] = reason
    return found


def functions() -> Result:
    """How many functions are short, flat, simple and have few variables."""
    names = list(code_lines())
    over = complex_functions(names)
    for found in run([*CODE_STYLE, *names], CODE, may_fail=True).splitlines():
        place, check, what = found.split(": ", 2)
        if check in FUNCTION_CHECKS:
            over[place].append(what.split(";")[0])
    bad = [f"{place} {', '.join(reasons)}" for place, reasons in sorted(over.items()) if reasons]
    share = 1 - len(bad) / len(over)
    summary = f"{share:.1%} of {len(over)} functions are within the limits"
    return Result(between(share, 1.0, 0.9, 20), summary, bad)


# Files


def files() -> Result:
    """How much of the code is in files that aren't long."""
    counts = {name: len(lines) for name, lines in code_lines().items()}
    long = {name: count for name, count in counts.items() if count > FILE_LINES}
    share = 1 - sum(long.values()) / sum(counts.values())
    summary = f"{share:.1%} of {sum(counts.values()):,} lines are in files of up to {FILE_LINES}"
    costs = [f"{name} has {count} lines" for name, count in long.items()]
    return Result(between(share, 1.0, 0.6, 10), summary, costs)


# Repetition


def repetition() -> Result:
    """How many lines are there twice."""
    run([*JSCPD, "--output", str(WORK), "."], CODE)
    report = json.loads((WORK / "jscpd-report.json").read_text())
    share = report["statistics"]["total"]["percentage"] / 100
    costs = []
    for clone in report["duplicates"]:
        first, second = clone["firstFile"], clone["secondFile"]
        places = f"{first['name']}:{first['start']} and {second['name']}:{second['start']}"
        costs.append(f"{clone['lines']} lines are the same at {places}")
    return Result(between(share, 0.01, 0.06, 10), f"{share:.2%} of the lines are repeated", costs)


# Structure


def python_module(file: str) -> str:
    """The name of a module of Python, written like one of Rust."""
    parts = Path(file).relative_to("python").with_suffix("").parts
    return "::".join(part for part in parts if part != "__init__")


def uses() -> Iterator[tuple[str, str]]:
    """Every module with each one that it uses."""
    install_cargo_tools()
    for package in packages():
        graph = run([*CARGO_MODULES, *ONLY_MODULES, "--package", package["name"]])
        yield from re.findall(r'"(\S+)" -> "(\S+)"', graph)
    graph = run([*IN_PROJECT, "ruff", "analyze", "graph", "python"])
    for user, used in json.loads(graph).items():
        yield from ((python_module(user), python_module(name)) for name in used)


def side_by_side(user: str, used: str) -> tuple[str, str, str] | None:
    """The module that has both, and which part of it each is in. None if one is in the other."""
    names = user.split("::"), used.split("::")
    for depth, (one, other) in enumerate(zip(*names, strict=False)):
        if one != other:
            return "::".join(names[0][:depth]), one, other
    return None


def cycles(uses: Iterable[tuple[str, str]]) -> list[str]:
    """Modules side by side of which each needs the other, itself or for what is inside of it."""
    siblings: dict[str, dict[str, set[str]]] = defaultdict(lambda: defaultdict(set))
    for parent, one, other in filter(None, itertools.starmap(side_by_side, uses)):
        siblings[parent][one].add(other)
    found = []
    for parent, graph in siblings.items():
        try:
            TopologicalSorter(graph).prepare()
        except CycleError as error:
            found.append(f"in {parent}: {' -> '.join(error.args[1])}")
    return found


def allowed_uses(design: str) -> dict[str, set[str]]:
    """What each crate may use by the table in the design: what it names, and what that uses."""
    allowed: dict[str, set[str]] = {}
    rows = re.findall(r"^\| `(ferrule-\w+)` \|.*\| ([^|]*?) ?\|$", design, re.MULTILINE)
    for crate, uses in rows:
        above = {f"ferrule-{name}" for name in re.findall(r"\w+", uses)}
        named = set(allowed) if uses == "all" else above
        allowed[crate] = named.union(*(allowed[name] for name in named))
    return allowed


def against_the_design() -> list[str]:
    """Crates that use more of the others than they may."""
    allowed = allowed_uses((TREE / "docs/design.md").read_text())
    wrong = []
    for package in packages():
        # Those of tests have another kind.
        needed = {each["name"] for each in package["dependencies"] if each["kind"] is None}
        more = needed.intersection(allowed) - allowed[package["name"]]
        wrong += [f"{package['name']} may not use {name}" for name in sorted(more)]
    return wrong


def languages_in_the_engine() -> list[str]:
    """Where the engine names a language. It has to work for all of them alike."""
    lines = [
        (f"{name}:{number}", line)
        for name, lines in code_lines().items()
        for number, line in enumerate(lines, 1)
        if name.startswith("crates/ferrule-engine/")
    ]
    return [
        f"{place} names {found[0]}" for place, line in lines if (found := LANGUAGE.search(line))
    ]


def structure() -> Result:
    """Whether the modules, the crates and the engine keep to themselves."""
    checks = {
        "no cycles between sibling modules": cycles(uses()),
        "crates depend as the design says": against_the_design(),
        "the engine names no language": languages_in_the_engine(),
    }
    good = [check for check, costs in checks.items() if not costs]
    costs = [cost for found in checks.values() for cost in found]
    return Result(5.0 * len(good), f"{len(good)} of 3 hold: {'; '.join(good)}", costs)


# API


def undocumented(tree: Path) -> list[str]:
    """The public items in Rust for which the compiler misses a doc comment."""
    command = ["cargo", "check", "--locked", "--workspace", "--lib", "--message-format", "json"]
    target = {"CARGO_TARGET_DIR": str(WORK / "checked" / tree.name)}
    found = []
    for line in run(command, tree, target).splitlines():
        message = json.loads(line).get("message") or {}
        if (message.get("code") or {}).get("code") == "missing_docs":
            place = message["spans"][0]
            found.append(f"{place['file_name']}:{place['line_start']} {message['message']}")
    return found


def without_docs() -> Path:
    """A copy in which nothing has a doc comment. All that the compiler misses there is public."""
    bare = WORK / "bare"
    shutil.copytree(TREE, bare, ignore=shutil.ignore_patterns(".git"), dirs_exist_ok=True)
    for path in bare.glob("crates/**/*.rs"):
        path.write_text(re.sub(r"^\s*//[/!].*\n", "", path.read_text(), flags=re.MULTILINE))
    return bare


def crates_with_example() -> tuple[list[str], list[str]]:
    """The crates that are a library for Rust: those with an example that works, and the others."""
    good: list[str] = []
    bad: list[str] = []
    for package in packages():
        if any("lib" in target["kind"] for target in package["targets"]):
            command = ["cargo", "test", "--locked", "--doc", "--package", package["name"]]
            works = re.search(r"ok\. [1-9]\d* passed", build(command, may_fail=True))
            (good if works else bad).append(package["name"])
    return good, bad


def api() -> Result:
    """How much of what others use is explained, and shown in an example."""
    build_package()
    python = json.loads(run([*IN_PROJECT, "python", "tests/python/examples.py"]))
    missing = [*undocumented(TREE), *python["undocumented"]]
    items = len(undocumented(without_docs())) + python["items"]
    good, bad = crates_with_example()
    good, bad = good + python["with example"], bad + python["without example"]
    explained, shown = 1 - len(missing) / items, len(good) / (len(good) + len(bad))
    summary = f"{explained:.1%} of {items} public items have a doc comment, and {shown:.1%} of "
    summary += f"{len(good) + len(bad)} crates and functions have an example that runs"
    points = between(explained, 1.0, 0.8, 7.5) + between(shown, 1.0, 0.8, 7.5)
    costs = [f"no doc comment: {item}" for item in missing] + [f"no example: {n}" for n in bad]
    return Result(points, summary, costs)


# Tests


def lines_hit(report: str) -> Iterator[tuple[str, int, bool]]:
    """A file, a line and whether it has run, for every line in a report in the format of lcov."""
    file = ""
    for line in report.splitlines():
        kind, _, value = line.partition(":")
        if kind == "SF":
            file = value.removeprefix(f"{TREE}/")
        elif kind == "DA":
            number, count = value.split(",")[:2]
            yield file, int(number), int(count) > 0


def tests() -> Result:
    """How many lines run when all tests do, those in Rust and those in Python."""
    build_package()
    python = [*IN_PROJECT, "--with", COVERAGE, "coverage"]
    build([*LLVM_COV, "clean", "--profraw-only"])
    build(["cargo", "test", "--locked", "--quiet", "--workspace"])
    build([*python, "run", "--source", "ferrule", "-m", "pytest", "--quiet"])
    report = build([*LLVM_COV, "report", "--lcov"]) + run([*python, "lcov", "-o", "-"])
    # The tests at the end of a file aren't among the lines that count.
    ends = {name: len(lines) for name, lines in code_lines().items()}
    hits = [(file, hit) for file, line, hit in lines_hit(report) if line <= ends.get(file, 0)]
    for folder in ("crates/", "python/"):
        if not any(file.startswith(folder) for file, _ in hits):
            raise SystemExit(f"the report says nothing about {folder}")
    missed = Counter(file for file, hit in hits if not hit)
    share = 1 - missed.total() / len(hits)
    costs = [f"{count} lines of {file} never run" for file, count in missed.most_common(10)]
    return Result(between(share, 0.9, 0.7, 10), f"{share:.1%} of {len(hits):,} lines run", costs)


# Extending


def is_part_of_ferrule(name: str) -> bool:
    """Whether a file is there already or belongs to Ferrule, and is no test or document."""
    is_there = (ROOT / name).exists() or name.startswith(("crates/", "definitions/", "python/"))
    return is_there and not (IS_TEST.search(name) or name.endswith(".md"))


def try_task(task: dict[str, Any]) -> str:
    """Applies what somebody has written for a task, and tests it. Gives what is wrong with it."""
    patch = str(TREE / "tests/extend" / task["patch"])
    if not Path(patch).exists():
        return "nobody has done it"
    changed = [
        line.split("\t")[2] for line in run(["git", "apply", "--numstat", patch]).splitlines()
    ]
    counted = [name for name in changed if is_part_of_ferrule(name)]
    if len(counted) > task["files"]:
        return f"it changes {len(counted)} files: {', '.join(counted)}"
    run(["git", "apply", patch])
    try:
        test = [*IN_PROJECT, "sh", "-c", f"{task['test']} && echo passed || echo failed"]
        works = build(test).endswith("passed\n")
    finally:
        run(["git", "apply", "--reverse", patch])
    return "" if works else "its test fails"


def extending() -> Result:
    """How many things can be added with few changes. Each was tried by somebody new to the code."""
    build_package()
    tasks = tomllib.loads((TREE / "tests/extend/tasks.toml").read_text())["task"]
    problems = {task["name"]: try_task(task) for task in tasks}
    costs = [f"{name}: {problem}" for name, problem in problems.items() if problem]
    done = len(tasks) - len(costs)
    return Result(4.0 * done, f"{done} of {len(tasks)} tasks change as few files as allowed", costs)


PARTS: dict[str, tuple[int, Callable[[], Result]]] = {
    "functions": (20, functions),
    "files": (10, files),
    "repetition": (10, repetition),
    "structure": (15, structure),
    "api": (15, api),
    "tests": (10, tests),
    "extending": (20, extending),
}


def main() -> None:
    """Prints the parts, and their sum if none is left out."""
    form = argparse.RawDescriptionHelpFormatter
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=form)
    parser.add_argument("parts", nargs="*", metavar="PART", choices=[*PARTS, []])
    asked = parser.parse_args().parts or list(PARTS)
    copy_to(TREE)
    copy_code()
    for folder in (TREE, CODE):
        # Git and the code style know a file by its path from here.
        run(["git", "init", "--quiet"], folder)
    total = 0.0
    for name in asked:
        worth, measure = PARTS[name]
        result = measure()
        total += result.points
        print(f"{name:11}{result.points:5.1f} of {worth}  {result.summary}", flush=True)
        for cost in result.costs:
            print(f"    {cost}", flush=True)
    if set(asked) == set(PARTS):
        print(f"{'score':11}{total:5.1f} of 100")


if __name__ == "__main__":
    main()
