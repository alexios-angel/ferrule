"""What the READMEs show is what happens."""

import os
import re
import shlex
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).parents[2]


def blocks(readme: str) -> list[tuple[str, str]]:
    """The language and the text of everything between two lines with ```."""
    text = (ROOT / readme).read_text()
    return re.findall(r"^```(\w+)\n(.*?)^```$", text, re.DOTALL | re.MULTILINE)


@pytest.mark.parametrize("readme", ["README.md", "docs/README.md"])
def test_the_examples_print_what_it_says(
    readme: str, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.chdir(ROOT)
    names: dict[str, object] = {}
    printed = ""
    for kind, text in blocks(readme):
        if kind == "python":
            assert printed == "", "the example before this one prints more than it says"
            exec(text, names)
            printed = capsys.readouterr().out
        elif kind == "text":
            assert printed == text
            printed = ""
    assert printed == ""
    assert {"equivalent", "check_rule"} < names.keys()


def test_the_commands_print_what_it_says() -> None:
    ferrule = Path(sys.executable).with_name("ferrule")
    shown = [text for kind, text in blocks("README.md") if kind == "console"]
    # Z3 comes with the package, and nobody has to put it on the path.
    environment = {**os.environ, "PATH": ""}
    for text in shown:
        command, expected = text.split("\n", 1)
        arguments = shlex.split(command.removeprefix("$ uv run ferrule "))
        done = subprocess.run(
            [ferrule, *arguments], cwd=ROOT, env=environment, capture_output=True, text=True
        )
        assert done.stdout == expected
    assert len(shown) == 3


@pytest.mark.parametrize(
    ("readme", "language"), [("README.md", "robot.k"), ("docs/README.md", "sums.k")]
)
def test_the_language_is_the_one_in_the_examples(readme: str, language: str) -> None:
    (shown,) = [text for kind, text in blocks(readme) if kind == "k"]
    assert shown == (ROOT / "examples" / language).read_text()
