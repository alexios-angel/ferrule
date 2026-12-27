#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.12"
# dependencies = []
# ///
"""Breaks the code on purpose, one place at a time, and shows whether a test notices.

The places are in breaks.toml. This works on a copy of the repository in target/broken.
"""

import argparse
import filecmp
import os
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TREE = ROOT / "target/broken/tree"
SKIPPED = {".git", ".venv", "scratch", "target"}
# A break can make a test run for ever.
MINUTES = 10
LOAD = """
from ferrule import Definition
Definition.builtin("pcode")
Definition.builtin("tree", language="c")
"""


def files(folder: Path) -> set[Path]:
    """Gives every file that matters, relative to the folder."""
    found = set()
    for place, folders, names in folder.walk():
        folders[:] = [name for name in folders if name not in SKIPPED]
        # A link to a folder is among the names.
        found |= {(place / name).relative_to(folder) for name in names if name not in SKIPPED}
    return found


def copy_repository() -> None:
    """Brings the copy up to date. What is the same keeps its date, so cargo builds little."""
    TREE.mkdir(parents=True, exist_ok=True)
    wanted = files(ROOT)
    for name in files(TREE) - wanted:
        (TREE / name).unlink()
    for name in wanted:
        source, copy = ROOT / name, TREE / name
        if not copy.exists() or not filecmp.cmp(source, copy, shallow=False):
            copy.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, copy)


def passes(command: list[str]) -> bool:
    """Runs a command in the copy, and says whether it succeeds. What it builds stays there too, so
    that nobody uses it by accident."""
    env = os.environ | {"CARGO_TARGET_DIR": str(TREE.parent / "target")}
    try:
        done = subprocess.run(
            command, cwd=TREE, env=env, capture_output=True, timeout=60 * MINUTES, check=False
        )
    except subprocess.TimeoutExpired:
        return False
    return done.returncode == 0


def cargo(arguments: str, *more: str) -> bool:
    """Runs cargo in the copy."""
    first, *rest = arguments.split()
    return passes(["cargo", first, "--quiet", *rest, *more])


def builds(test: str) -> bool:
    """Says whether the code still compiles, or the definitions still load."""
    if test.startswith("pytest"):
        # `uv run` builds the package again when a file has changed.
        return passes(["uv", "run", "--locked", "--quiet", "python", "-c", LOAD])
    return cargo(test, "--no-run")


def succeeds(test: str) -> bool:
    """Runs some tests."""
    if test.startswith("pytest"):
        return passes(["uv", "run", "--locked", "--quiet", *test.split(), "--exitfirst"])
    return cargo(test)


def try_break(place: dict[str, str]) -> str:
    """Breaks one place, runs its tests and repairs it. Gives what is wrong with the tests."""
    path = TREE / place["file"]
    text = path.read_text()
    if text.count(place["old"]) != 1:
        return f"the old text is there {text.count(place['old'])} times"
    path.write_text(text.replace(place["old"], place["new"]))
    try:
        if not builds(place["test"]):
            return "it doesn't compile"
        return "NOT NOTICED" if succeeds(place["test"]) else ""
    finally:
        path.write_text(text)


def main() -> int:
    """Checks the tests as they are first, because one that always fails notices nothing."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--only", default="", help="only breaks whose description has this text")
    only = parser.parse_args().only
    listed = tomllib.loads((ROOT / "tests/breaks.toml").read_text())["break"]
    places = [place for place in listed if only in place["why"]]
    copy_repository()
    for test in sorted({place["test"] for place in places}):
        if not succeeds(test):
            print(f"these fail already: {test}")
            return 1
    bad = 0
    for place in places:
        problem = try_break(place)
        bad += bool(problem)
        print(f"{problem or 'noticed'}: {place['why']}", flush=True)
    print(f"{len(places) - bad} of {len(places)} breaks were noticed")
    return 1 if bad or not places else 0


if __name__ == "__main__":
    sys.exit(main())
