"""What tasks.toml asks of the question where a program does something undefined."""

import subprocess
import sys
from pathlib import Path

import pytest

from ferrule import Always, Definition, GaveUp, NotAlways

TREE = Path(__file__).parents[2] / "definitions/tree.k"

NEVER = [
    "uint32 f(uint32 a, uint32 b) { return a + b; }",
    "int32 f(int32 a) { if (a < 100) { return a + 1; } return a; }",
    "uint32 f(uint32 a, uint32 b) { if (b == 0) { return 0; } return a / b; }",
]
SOMETIMES = [
    ("int32 f(int32 a) { return a + 1; }", {(2**31 - 1,)}),
    ("uint32 f(uint32 a) { return 7 / (a ^ 77777); }", {(77777,)}),
    ("int8 f(int8 a) { if (a == 3) { return a / (a - 3); } return a; }", {(3,)}),
]


@pytest.fixture(scope="module")
def c() -> Definition:
    return Definition.builtin("tree", language="c")


@pytest.mark.parametrize("code", NEVER)
def test_a_program_that_is_defined(c: Definition, code: str) -> None:
    assert isinstance(c.defined(c.parse(code)), Always)


@pytest.mark.parametrize(("code", "inputs"), SOMETIMES)
def test_an_input_for_which_it_is_not(
    c: Definition, code: str, inputs: set[tuple[int, ...]]
) -> None:
    program = c.parse(code)
    answer = c.defined(program)
    assert isinstance(answer, NotAlways)
    numbers = tuple(number.value for number in answer.input.args[0])
    assert numbers in inputs
    (cell,) = c.run(program, answer.input).term.findall("<k>")
    assert str(cell.args[0]).startswith("undefined(")


def test_it_gives_up_when_it_cannot_tell(c: Definition) -> None:
    loop = "uint32 f(uint32 a) { while (a != 7) { a = a * 3 + 1; } return a; }"
    assert isinstance(c.defined(c.parse(loop)), GaveUp)


@pytest.mark.parametrize(
    ("code", "printed"),
    [(NEVER[0], "defined for every input\n"), (SOMETIMES[0][0], "undefined for input(")],
)
def test_the_command(tmp_path: Path, code: str, printed: str) -> None:
    program = tmp_path / "program.tree"
    program.write_text(code)
    command = [sys.executable, "-m", "ferrule", "defined", str(TREE), str(program)]
    done = subprocess.run(command, capture_output=True, text=True, check=True)
    assert done.stdout.startswith(printed)
