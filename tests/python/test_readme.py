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
    assert len(examples) == 9
    assert printed == [
        "returned(11p32) returned(11p32)",
        'returned(2147483649p32) undefined("a signed overflow")',
        "the limit on steps was reached",
        "Always()",
        "['0x1000', '0x1010', '0x1020', '0x1030']",
        "{'register[0, 4]': 'register[48, 4]', 'register[48, 4]': 'register[0, 4]'}",
        "ListItem(77p32)",
        "('0x1000(a0)',) returned((uint32)(uint8)r0)",
        "ListItem(2480615912p32) ListItem(1832948318p32)",
        "undefined behaviour: a signed overflow",
        "  original: ends with returned(1851545252p32) (at 0x1003)",
        '  proposed: ends with undefined("a signed overflow")',
        "the same",
        "True",
        "True ListItem(8p32) ListItem(4294967285p32)",
        "False {'A at call 1': '-624616135'}",
        "True",
        "True",
        *[f"tests/proofs/imp-loops.k:{line} Proved" for line in (9, 17, 23, 29)],
    ]
