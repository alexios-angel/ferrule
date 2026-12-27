"""The breaks take minutes to run, so this only checks that each still finds its place."""

import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def test_every_break_finds_its_text() -> None:
    places = tomllib.loads((ROOT / "tests/breaks.toml").read_text())["break"]
    lost = [p["why"] for p in places if (ROOT / p["file"]).read_text().count(p["old"]) != 1]
    assert places
    assert not lost
