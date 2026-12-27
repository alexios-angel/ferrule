"""Finds the Z3 that questions about unknown inputs need."""

import os
import shutil
from functools import cache
from importlib.metadata import PackageNotFoundError, files


def z3() -> str:
    """The program to run: `FERRULE_Z3`, or the one that was installed with Ferrule."""
    return os.environ.get("FERRULE_Z3") or _installed()


@cache
def _installed() -> str:
    try:
        parts = files("z3-solver") or []
    except PackageNotFoundError:
        parts = []
    programs = (part.locate() for part in parts if part.name in ("z3", "z3.exe"))
    return next(map(str, programs), None) or shutil.which("z3") or "z3"
