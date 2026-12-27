"""The examples in the README work as they are written."""

import re
from pathlib import Path

import pytest

ROOT = Path(__file__).parents[2]


def test_the_examples_run(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    examples = re.findall(r"```python\n(.*?)```", (ROOT / "README.md").read_text(), re.DOTALL)
    monkeypatch.chdir(ROOT)
    exec("\n".join(examples), {})
    printed = capsys.readouterr().out.splitlines()
    assert len(examples) == 3
    assert printed[-1] == "the limit on steps was reached"
    assert "'sum': 5050" in printed[-2]
