"""The `ferrule` command that comes with the package."""

import subprocess
import sys

from conftest import RECORDED


def ferrule(*args: object) -> subprocess.CompletedProcess[str]:
    command = [sys.executable, "-m", "ferrule", *map(str, args)]
    return subprocess.run(command, capture_output=True, text=True, check=False)


def test_it_runs_a_program() -> None:
    start = RECORDED / "imp/results/sum.imp.start.kore"
    done = ferrule("run", RECORDED / "imp/definition.kore", start, "--statistics")
    assert (done.returncode, "5050" in done.stdout) == (0, True)
    assert " steps in " in done.stderr


def test_it_has_an_exit_code() -> None:
    assert ferrule("--version").stdout.startswith("ferrule ")
    assert ferrule("walk").returncode == 2
    missing = ferrule("run", "nowhere.kore", "nothing.kore")
    assert (missing.returncode, missing.stderr.startswith("nowhere.kore: ")) == (1, True)
