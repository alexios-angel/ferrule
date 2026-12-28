"""A copy of the repository, for the scripts here that change its code to see what happens."""

import filecmp
import shutil
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SKIPPED = {".git", ".venv", "scratch", "target"}


def files(folder: Path) -> set[Path]:
    """Gives every file that matters, relative to the folder."""
    found = set()
    for place, folders, names in folder.walk():
        folders[:] = [name for name in folders if name not in SKIPPED]
        # A link to a folder is among the names.
        found |= {(place / name).relative_to(folder) for name in names if name not in SKIPPED}
    return found


def copy_to(tree: Path) -> None:
    """Brings a copy up to date. What is the same keeps its date, so cargo builds little."""
    tree.mkdir(parents=True, exist_ok=True)
    wanted = files(ROOT)
    for name in files(tree) - wanted:
        (tree / name).unlink()
    for name in wanted:
        source, copy = ROOT / name, tree / name
        if not copy.exists() or not filecmp.cmp(source, copy, shallow=False):
            copy.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, copy)
