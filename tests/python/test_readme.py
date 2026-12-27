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
    assert len(examples) == 4
    assert printed == [
        "returned(11p32) returned(11p32)",
        'returned(2147483649p32) undefined("a signed overflow")',
        "the limit on steps was reached",
    ]
