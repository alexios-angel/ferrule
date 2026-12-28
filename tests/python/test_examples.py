"""The examples in the documentation of the Python package are right."""

from pathlib import Path

import pytest

from examples import example, is_function, public_items, works

ROOT = Path(__file__).parents[2]
FUNCTIONS = {name: item for name, item in public_items() if is_function(item)}


@pytest.mark.parametrize("name", FUNCTIONS)
def test_a_function_has_an_example_that_works(name: str, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.chdir(ROOT)
    assert works(example(name, FUNCTIONS[name]))
