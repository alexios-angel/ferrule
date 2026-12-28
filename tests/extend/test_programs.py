"""What tasks.toml asks of a language of one's own, with a program in Rust and one in Python."""

import subprocess
import sys
from pathlib import Path

import pytest

FOLDER = Path(__file__).parents[2] / "bits"
PROGRAMS = {"Rust": ["cargo", "run", "--quiet", "--"], "Python": [sys.executable, "bits.py"]}
ASKED = [
    (["a | b", "(a ^ b) + (a & b)", "12", "10"], "14\nsame\n"),
    (["a | b", "a + b", "12", "10"], "14\ndifferent\n"),
    (["a - b", "a + ~b + 1", "3", "5"], "65534\nsame\n"),
    # `+` goes before `&`, and what comes first is worked out first.
    (["a - b - 1 & 255", "(a - (b + 1)) & 255", "0", "0"], "255\nsame\n"),
    (["a ^ b & 12", "(a ^ b) & 12", "1", "4"], "5\ndifferent\n"),
]


@pytest.mark.parametrize("program", PROGRAMS)
@pytest.mark.parametrize(("arguments", "printed"), ASKED)
def test_it_says_what_it_should(program: str, arguments: list[str], printed: str) -> None:
    command = [*PROGRAMS[program], *arguments]
    done = subprocess.run(command, cwd=FOLDER, capture_output=True, text=True, check=False)
    assert (done.stdout, done.returncode) == (printed, 0), done.stderr
