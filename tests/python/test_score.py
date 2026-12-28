"""The score counts as it says. What it asks other tools isn't tested here."""

import pytest

from score import allowed_uses, between, cycles, is_part_of_ferrule

DESIGN = """
| Crate | Holds | Uses |
|---|---|---|
| `ferrule-term` | terms | |
| `ferrule-kore` | a definition | term |
| `ferrule-engine` | rules | kore |
| `ferrule-py` | the package | all |
"""


def test_points_fall_evenly() -> None:
    shares = {1.0: 20, 0.95: 10, 0.9: 0, 0.5: 0}
    for share, points in shares.items():
        assert between(share, full=1.0, none=0.9, worth=20) == pytest.approx(points)
    # Less is better for some.
    for share, points in {0.0: 10, 0.01: 10, 0.035: 5, 0.06: 0, 1.0: 0}.items():
        assert between(share, full=0.01, none=0.06, worth=10) == pytest.approx(points)


def test_only_neighbours_make_a_cycle() -> None:
    assert not cycles([("crate::a", "crate::b"), ("crate::b", "crate::c")])
    # A module and what is inside of it belong together.
    assert not cycles([("crate::a", "crate::a::x"), ("crate::a::x", "crate::a")])
    (found,) = cycles([("crate::a::x", "crate::b"), ("crate::b", "crate::a::y")])
    assert found.startswith("in crate: ") and "a -> b" in found


def test_a_crate_may_use_what_the_design_says() -> None:
    allowed = allowed_uses(DESIGN)
    assert allowed["ferrule-term"] == set()
    assert allowed["ferrule-engine"] == {"ferrule-kore", "ferrule-term"}
    assert allowed["ferrule-py"] == {"ferrule-engine", "ferrule-kore", "ferrule-term"}


def test_tests_and_documents_dont_count_as_changes() -> None:
    counted = ["crates/ferrule-term/src/new.rs", "definitions/new.k", "Cargo.toml"]
    others = [
        "README.md",
        "crates/ferrule-term/tests/new.rs",
        "tests/k/new.py",
        "my/own/program.rs",
    ]
    assert [name for name in counted + others if is_part_of_ferrule(name)] == counted
