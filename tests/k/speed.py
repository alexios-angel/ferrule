#!/usr/bin/env -S uv run --no-project
"""Compare the speed and the memory of the real K and of Ferrule on the programs in `long`.

Both start with the same configuration, and have to end in the same one after the same number of
steps. K's part needs the container that record.py uses. Its rules are compiled with -O2, the
fastest that K offers.
"""

import argparse
import json
import re
import statistics
import subprocess
import time
from pathlib import Path

from record import HERE, IMAGE, LANGUAGES

FERRULE = HERE.parent.parent / "target/release/ferrule"
PROGRAMS = HERE / "long"
RUNS = 3
LONGEST = 100
# How coreutils' `timeout` says that it stopped a command.
TOOK_TOO_LONG = 124


def shortest_time(command: list[str]) -> float:
    """The seconds that the quickest of some runs takes."""
    times = []
    for _ in range(RUNS):
        start = time.perf_counter()
        # Python's own timeout looks only every 50 ms whether the command has ended.
        subprocess.run(["timeout", str(LONGEST), *command], check=True, stdout=subprocess.DEVNULL)
        times.append(time.perf_counter() - start)
    return min(times)


def most_memory(command: list[str]) -> int:
    """The most MiB that a command needs. What the system says at its end counts Python as well."""
    most = 0
    with subprocess.Popen(command, stdout=subprocess.DEVNULL) as child:
        while child.poll() is None:
            peak = re.search(r"VmHWM:\s+(\d+)", Path(f"/proc/{child.pid}/status").read_text())
            most = int(peak[1]) if peak else most
            time.sleep(0.001)
    return most // 1024


def measure(first_step: list[str], all_steps: list[str]) -> dict[str, float]:
    """The time without what it takes to get started, and the memory."""
    seconds = shortest_time(all_steps) - shortest_time(first_step)
    return {"seconds": seconds, "memory": most_memory(all_steps)}


def configurations(program: Path, build: Path) -> tuple[Path, Path]:
    """The files for the first and the last configuration of a program."""
    return build / f"{program.name}.start.kore", build / f"{program.name}.end.kore"


def compile_with_k(language: str, build: Path) -> Path:
    """In the container: let K make a program out of a definition."""
    folder = build / f"{language}-fast"
    if not (folder / "interpreter").exists():
        source, main, _ = LANGUAGES[language]
        command = ["kompile", source, "--main-module", main, "--syntax-module", f"{main}-SYNTAX"]
        command += ["--backend", "llvm", "-O2", "--output-definition", str(folder)]
        subprocess.run(command, check=True, cwd=HERE / language, capture_output=True)
    return folder


def start_with_k(program: Path, folder: Path, start: Path) -> None:
    """In the container: write the first configuration of a program."""
    command = ["krun", str(program), "--definition", str(folder), "--depth", "0"]
    command += ["--output", "kore"]
    if program.suffix != ".imp":
        command += ["--io", "off"]
    start.write_bytes(subprocess.run(command, check=True, stdout=subprocess.PIPE).stdout)


def run_with_k(program: Path, build: Path) -> dict[str, float] | None:
    """In the container: measure K's interpreter. None if the program takes too long."""
    folder = compile_with_k(program.suffix[1:], build)
    start, end = configurations(program, build)
    start_with_k(program, folder, start)
    command = [str(folder / "interpreter"), str(start)]
    try:
        result = measure([*command, "1", "/dev/null"], [*command, "-1", "/dev/null"])
    except subprocess.CalledProcessError as error:
        if error.returncode == TOOK_TOO_LONG:
            return None
        raise
    # K adds to the end of a file that is there already.
    end.unlink(missing_ok=True)
    subprocess.run([*command, "-1", str(end), "--statistics"], check=True)
    steps, configuration = end.read_text().split("\n", 1)
    end.write_text(configuration)
    return {"steps": int(steps), **result}


def ask_k(program: Path, build: Path) -> dict[str, float] | None:
    """Run this script again where K is."""
    command = ["podman", "run", "--rm", "--network=none", "--memory=3g", "--memory-swap=3g"]
    command += ["--ulimit", "core=1:1", "-v", f"{HERE}:/work:ro", "-v", f"{build.resolve()}:/build"]
    command += [IMAGE, "python3", "-B", "/work/speed.py", "/build", program.name, "--inside"]
    done = subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True)
    measured: dict[str, float] | None = json.loads(done.stdout)
    return measured


def run_with_ferrule(program: Path, build: Path) -> dict[str, float]:
    """The same for Ferrule. `same` says whether it ends in the configuration that K has written."""
    definition = HERE / program.suffix[1:] / "definition.kore"
    start, end = map(str, configurations(program, build))
    command = [str(FERRULE), "run", str(definition)]
    result = measure([*command, start, "--depth", "1"], [*command, start])
    done = subprocess.run([*command, start, "--statistics"], capture_output=True, text=True)
    steps = done.stderr.split(" steps")[0].split()[-1]
    # The two write the same term in different ways, so Ferrule prints K's once more.
    theirs = subprocess.run([*command, end, "--depth", "0"], capture_output=True, text=True)
    return {"steps": int(steps), "same": done.stdout == theirs.stdout != "", **result}


def compare(program: Path, build: Path) -> float | None:
    """Print one line about a program, and say how many times as fast Ferrule is."""
    theirs, ours = ask_k(program, build), run_with_ferrule(program, build)
    line = f"{program.name:22}{ours['steps']:>12,}"
    end = f"{ours['seconds']:8.3f} s {ours['memory']:4} MiB"
    if theirs is None:
        print(f"{line}{f'no end after {LONGEST} s':>19}{end}", flush=True)
        return None
    factor = theirs["seconds"] / ours["seconds"]
    equal = "yes" if ours["same"] and ours["steps"] == theirs["steps"] else "NO"
    line += f"{theirs['seconds']:8.3f} s {theirs['memory']:4} MiB"
    print(f"{line}{end}{factor:8.1f}x  {equal}", flush=True)
    return factor


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build", type=Path, help="a folder for what K compiles")
    parser.add_argument("programs", nargs="*", help="only these from the folder `long`")
    parser.add_argument("--inside", action="store_true", help="this is the container")
    options = parser.parse_args()
    options.build.mkdir(parents=True, exist_ok=True)
    programs = [PROGRAMS / name for name in options.programs] or sorted(PROGRAMS.iterdir())
    if options.inside:
        print(json.dumps(run_with_k(programs[0], options.build)))
        return
    print(f"{'':22}{'steps':>12}{'K':>19}{'Ferrule':>19}{'faster':>9}  same end")
    factors = [compare(program, options.build) for program in programs]
    found = [factor for factor in factors if factor]
    fast, mean = sum(factor >= 10 for factor in found), statistics.geometric_mean(found)
    print(f"{fast} of {len(found)} are at least 10 times as fast. The mean is {mean:.1f} times.")


if __name__ == "__main__":
    main()
