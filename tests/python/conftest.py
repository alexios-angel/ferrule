"""The definitions that the tests share. The real K has compiled them: see tests/k/README.md."""

from pathlib import Path

import pytest

from ferrule import Definition

RECORDED = Path(__file__).parents[1] / "k"


@pytest.fixture(scope="session")
def imp() -> Definition:
    """A small language with integers, loops and variables."""
    return Definition.from_kore(RECORDED / "imp/definition.kore")


@pytest.fixture(scope="session")
def builtins() -> Definition:
    """All of K's own operations, and machine integers of several widths."""
    return Definition.from_kore(RECORDED / "builtins/definition.kore")
