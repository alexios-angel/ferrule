"""The functions in `functions.c`, and the inputs they are tried with."""

import random
from itertools import product
from typing import NamedTuple

from cases import FOLDER, TYPES, values

# Where the buffer is that pointers point into, and what is in it at the start.
BUFFER = 0x10000
CONTENTS = bytes([3, 0, 0, 0, 5, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0x7F, 0xFE, 0xFF, 0xFF, 0xFF]) + bytes(
    [7, 97, 0, 200, 0, 0, 0, 128, 3, 0, 0, 0, 1, 2, 3, 0]
)
OFFSETS = [0, 4, 2, 13]
# What the functions `ask` gives, one for each call.
ANSWERS = [1000, -7]
EXTERNS = {"ask": ("int32", ["int32"]), "tell": ("void", ["int32", "int32"])}


class Function(NamedTuple):
    """A function that is C and also a tree."""

    name: str
    result: str
    parameters: list[str]
    text: str

    def inputs(self) -> list[tuple[int, ...]]:
        """The arguments as bits, or as offsets into the buffer."""
        each = [OFFSETS if "*" in kind else values(kind) for kind in self.parameters]
        every = list(product(*each))
        return sorted(random.Random(0).sample(every, min(len(every), 49)))


def functions() -> dict[str, Function]:
    """All of them, by their names."""
    found = {}
    for text in (FOLDER / "functions.c").read_text().strip().split("\n\n"):
        head, _, rest = text.partition("(")
        result, name = head.rsplit(" ", 1)
        kinds = [part.strip().rsplit(" ", 1)[0] for part in rest.partition(")")[0].split(",")]
        found[name] = Function(name, result, kinds, text)
    return found


def size(kind: str) -> int:
    """The size of a type in bytes."""
    return 8 if "*" in kind else TYPES[kind] // 8
