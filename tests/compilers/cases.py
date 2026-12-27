"""The operators, types and values with which the definitions are compared with real compilers."""

import struct
from itertools import product
from pathlib import Path
from typing import NamedTuple

FOLDER = Path(__file__).parent

SIGNED = {"int8": 8, "int16": 16, "int32": 32, "int64": 64}
UNSIGNED = {"uint8": 8, "uint16": 16, "uint32": 32, "uint64": 64}
INTEGERS = SIGNED | UNSIGNED
FLOATS = {"float32": 32, "float64": 64}
TYPES = INTEGERS | {"bool": 8} | FLOATS

ARITHMETIC = {"plus": "+", "minus": "-", "times": "*", "over": "/"}
BITS = {"and": "&", "xor": "^", "or": "|"}
SHIFTS = {"left": "<<", "right": ">>"}
COMPARISONS = {
    "less": "<",
    "lessEqual": "<=",
    "greater": ">",
    "greaterEqual": ">=",
    "equal": "==",
    "notEqual": "!=",
}
OPERATORS = ARITHMETIC | {"modulo": "%"} | BITS | SHIFTS | {"rightUnsigned": ">>>"} | COMPARISONS


def float_bits(value: float, width: int) -> int:
    """The bits of a float."""
    return int.from_bytes(struct.pack("<d" if width == 64 else "<f", value), "little")


def values(kind: str) -> list[int]:
    """Bits of this type at which something changes."""
    width = TYPES[kind]
    if kind == "bool":
        return [0, 1]
    if kind in FLOATS:
        numbers = [0.0, -0.0, 1.5, -2.5, 3e9, float("inf"), float("nan")]
        return [float_bits(number, width) for number in numbers]
    top = 1 << (width - 1)
    return [0, 1, 7, width, top - 1, top, 2 * top - 1]


def conversion_values(kind: str) -> list[int]:
    """More bits, because there are fewer conversions than operators."""
    if kind not in FLOATS:
        return values(kind)
    numbers = [0.9, -0.9, 127.5, 128.0, -128.9, -129.0, 255.9, 256.0, 65535.5, -32769.0]
    numbers += [2147483520.0, 2147483648.0, -2147483648.0, 4294967296.0, 2.0**63, -(2.0**63), 2e19]
    return values(kind) + [float_bits(number, TYPES[kind]) for number in numbers]


class Case(NamedTuple):
    """An operator with the types of its operands. A cast has its target as the second one."""

    name: str
    left: str
    right: str = ""

    def inputs(self) -> list[tuple[int, ...]]:
        """The bits of the operands, in the order of the results."""
        if self.name == "cast":
            return [(value,) for value in conversion_values(self.left)]
        if not self.right:
            return [(value,) for value in values(self.left)]
        return list(product(values(self.left), values(self.right)))


def fits(name: str, left: str, right: str) -> bool:
    """Whether some language has this operator for these types."""
    floats = left in FLOATS or right in FLOATS
    return not (floats and (name in BITS or name in SHIFTS or name in {"modulo", "rightUnsigned"}))


# Two different types can meet in many ways, and C is asked for all of them.
MIXED = [
    ("int8", "uint32"),
    ("uint16", "int32"),
    ("int32", "uint32"),
    ("uint32", "int64"),
    ("float32", "int64"),
    ("bool", "int16"),
]


def cases(language: str) -> list[Case]:
    """What to ask a compiler."""
    if language == "javascript":
        binary = [Case(name, "float64", "float64") for name in OPERATORS]
        return [*binary, Case("neg", "float64"), Case("inv", "float64"), Case("not", "float64")]
    unary = [Case(name, kind) for name in ("neg", "inv", "not") for kind in TYPES]
    casts = [Case("cast", left, right) for left, right in product(TYPES, repeat=2)]
    pairs = list(product(TYPES, repeat=2)) if language == "c" else [(kind, kind) for kind in TYPES]
    if language in {"c-wrapv", "cpp", "java"}:
        pairs += MIXED
    binary = [Case(name, *pair) for name in OPERATORS for pair in pairs if fits(name, *pair)]
    return [case for case in [*binary, *unary, *casts] if allowed(language, case)]


def allowed(language: str, case: Case) -> bool:
    """Whether a program with this case compiles."""
    kinds = {case.left, case.right} - {""}
    if case.name == "inv" and kinds & set(FLOATS):
        return False
    if language in {"c", "c-wrapv", "cpp"}:
        return case.name != "rightUnsigned"
    if language == "java":
        return allowed_in_java(case, kinds)
    return allowed_in_rust(case, kinds)


def allowed_in_java(case: Case, kinds: set[str]) -> bool:
    """Java's only unsigned type is `char`, and Booleans aren't numbers."""
    if kinds & {"uint8", "uint32", "uint64"}:
        return False
    if "bool" not in kinds:
        return case.name != "not"
    names = {"not", "cast", "equal", "notEqual", *BITS}
    return kinds == {"bool"} and case.name in names


def allowed_in_rust(case: Case, kinds: set[str]) -> bool:
    """Rust converts nothing by itself."""
    if case.name == "rightUnsigned":
        return False
    if case.name == "neg":
        return case.left not in UNSIGNED and case.left != "bool"
    if case.name == "not":
        return case.left not in FLOATS
    if case.name == "inv":
        return False
    if case.name == "cast":
        return case.right != "bool" and not (case.left == "bool" and case.right in FLOATS)
    return "bool" not in kinds or case.name in BITS or case.name in COMPARISONS


class Result(NamedTuple):
    """What a compiler gives for a case: a type, and bits, `nan`, or `!` if it isn't defined."""

    kind: str
    values: list[str]


def recorded(name: str) -> dict[tuple[str, ...], Result]:
    """Reads the results of a compiler."""
    results = {}
    for line in (FOLDER / f"{name}.txt").read_text().splitlines():
        case, _, result = line.partition(" = ")
        kind, *found = result.split()
        results[tuple(case.split())] = Result(kind, found)
    return results
