"""Editors and type checkers read the stubs, which maturin makes from the Rust code."""

import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).parents[2]
STUBS = "ferrule/_native.pyi"


def test_the_stubs_belong_to_the_code(tmp_path: Path) -> None:
    """If they don't: uv run maturin generate-stubs --out python"""
    command = ["maturin", "generate-stubs", "--locked", "--interpreter", sys.executable]
    subprocess.run([*command, "--out", tmp_path], cwd=ROOT, check=True)
    assert (tmp_path / STUBS).read_text() == (ROOT / "python" / STUBS).read_text()
