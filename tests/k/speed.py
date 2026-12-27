#!/usr/bin/env -S uv run --no-project
"""Compare the speed and the memory of the real K and of Ferrule on the same long programs.

Both start with the same configuration, and have to end in the same one. K's part needs the
container that record.py uses. Its rules are compiled with -O2, the fastest that K offers.
"""

import argparse
import os
import subprocess
import time
from pathlib import Path

from record import HERE, IMAGE, LANGUAGES

ROOT = HERE.parent.parent
# For each language, a program that adds up the numbers from 1 to 100, and how far it goes here.
LOOPS = {
    "imp": ("sum.imp", 1_000_000),
    "simple": ("loop.simple", 100_000),
    "kool": ("loop.kool", 100_000),
}
RUNS = 5
LONGEST = 300


def measure(command: list[str], runs: int = RUNS) -> tuple[float, int]:
    """The shortest time in seconds of some runs, and the most memory in MiB."""
    times, memory = [], 0
    for _ in range(runs):
        start = time.perf_counter()
        child = subprocess.Popen(["timeout", str(LONGEST), *command], stdout=subprocess.DEVNULL)
        _, status, used = os.wait4(child.pid, 0)
        times.append(time.perf_counter() - start)
        child.returncode = os.waitstatus_to_exitcode(status)
        if child.returncode:
            raise subprocess.CalledProcessError(child.returncode, command)
        memory = max(memory, used.ru_maxrss // 1024)
    return min(times), memory


def compile_with_k(language: str, folder: Path) -> None:
    """In the container: let K make a program out of a definition."""
    source, main, _ = LANGUAGES[language]
    command = ["kompile", source, "--main-module", main, "--syntax-module", f"{main}-SYNTAX"]
    command += ["--backend", "llvm", "-O2", "--output-definition", str(folder)]
    subprocess.run(command, check=True, cwd=HERE / language, capture_output=True)


def interpret(language: str, build: Path) -> None:
    """In the container: time K's interpreter for one step and to the end."""
    folder = build / f"{language}-fast"
    if not (folder / "interpreter").exists():
        compile_with_k(language, folder)
        return
    start, out = build / f"{language}.start.kore", build / f"{language}.end.kore"
    try:
        for depth in ("1", "-1"):
            # K adds to the end of a file that is there already.
            line = f"rm -f {out}; exec {folder}/interpreter {start} {depth} {out} --statistics"
            seconds, memory = measure(["sh", "-c", line])
            print(depth, seconds, memory, out.read_text().split("\n", 1)[0], flush=True)
    except subprocess.CalledProcessError as error:
        print(f"no end after {LONGEST} s" if error.returncode == 124 else error)


def ask_k(language: str, build: Path) -> str:
    """Run this script again where K is."""
    command = ["podman", "run", "--rm", "--network=none", "--memory=3g", "--memory-swap=3g"]
    command += ["--ulimit", "core=1:1", "-v", f"{HERE}:/work", "-v", f"{build.resolve()}:/build"]
    command += [IMAGE, "python3", "-B", "/work/speed.py", "--inside", "/build", language]
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True).stdout


def report(name: str, steps: int, seconds: float, memory: int) -> None:
    """Print one line of the comparison."""
    speed = steps / seconds / 1e6
    print(f"  {name:8}{steps:>12,} steps {seconds:8.3f} s {speed:8.2f} million/s {memory:6} MiB")


def report_k(lines: list[str]) -> bool:
    """Print what K's part has measured, and say whether the program has ended."""
    if len(lines) != 2 or not lines[1].startswith("-1 "):
        print(f"  K: {lines[-1]}")
        return False
    _, seconds, memory, steps = lines[1].split()
    report("K", int(steps), float(seconds) - float(lines[0].split()[1]), int(memory))
    return True


def time_ferrule(command: list[str]) -> str:
    """Report on Ferrule's part, and give the configuration at the end."""
    idle, _ = measure([*command, "--depth", "1"])
    seconds, memory = measure(command)
    done = subprocess.run([*command, "--statistics"], check=True, capture_output=True, text=True)
    steps = done.stderr.split(" steps")[0].split()[-1]
    report("Ferrule", int(steps), seconds - idle, memory)
    return done.stdout


def compare(language: str, build: Path) -> None:
    """Run one program with both. The time that each needs to get started is taken off."""
    program, rounds = LOOPS[language]
    start, end = build / f"{language}.start.kore", build / f"{language}.end.kore"
    recorded = HERE / language / "results" / f"{program}.start.kore"
    start.write_text(recorded.read_text().replace('"100"', f'"{rounds}"'))
    print(f"{language}, {rounds:,} rounds")
    if not (build / f"{language}-fast" / "interpreter").exists():
        ask_k(language, build)
    ended = report_k(ask_k(language, build).splitlines())

    command = [str(ROOT / "target/release/ferrule"), "run"]
    command += [str(HERE / language / "definition.kore")]
    ours = time_ferrule([*command, str(start)])
    if ended:
        # The two write the same term in different ways, so Ferrule prints K's once more.
        end.write_text(end.read_text().split("\n", 1)[1])
        command += [str(end), "--depth", "0"]
        theirs = subprocess.run(command, check=True, capture_output=True, text=True).stdout
        print(f"  the same end: {'yes' if ours == theirs else 'NO'}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build", type=Path, help="a folder for what K compiles")
    parser.add_argument("languages", nargs="*", default=list(LOOPS))
    parser.add_argument("--inside", action="store_true", help="this is the container")
    options = parser.parse_args()
    options.build.mkdir(parents=True, exist_ok=True)
    for language in options.languages:
        (interpret if options.inside else compare)(language, options.build)


if __name__ == "__main__":
    main()
