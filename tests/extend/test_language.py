"""What tasks.toml asks of OpenCL C in the tree."""

import pytest

from ferrule import Definition, Different, Same, check_rule, equivalent

FUNCTION = "{} f(int32 a, uint32 b, uint64 c, uint8 d) {{ return {}; }}"
RIGHT = [
    # A shift only looks at the lowest bits of the distance.
    ("int32", "a << 33", "a << 1"),
    ("int32", "a >> 35", "a >> 3"),
    ("uint32", "b >> a", "b >> (a & 31)"),
    ("uint64", "c << a", "c << (a & 63)"),
    # It has a result for negative numbers as well. The product has none if it is too large.
    ("int32", "a * 2", "a << 1"),
    # The sum of two unsigned numbers wraps around.
    ("int32", "b + 1 > b", "b != 4294967295"),
]
WRONG = [
    ("int32", "a << 1", "a * 2"),
    ("int32", "a << 33", "a << 2"),
    # Eight bits become an int before they are added.
    ("int32", "d + d", "(uint8) (d + d)"),
]


@pytest.fixture(scope="module")
def opencl() -> Definition:
    return Definition.builtin("tree", language="opencl")


@pytest.mark.parametrize(("kind", "before", "after"), RIGHT)
def test_the_same(opencl: Definition, kind: str, before: str, after: str) -> None:
    before, after = (FUNCTION.format(kind, body) for body in (before, after))
    assert isinstance(equivalent(opencl.parse(before), opencl.parse(after)), Same)


@pytest.mark.parametrize(("kind", "before", "after"), WRONG)
def test_different(opencl: Definition, kind: str, before: str, after: str) -> None:
    before, after = (FUNCTION.format(kind, body) for body in (before, after))
    assert isinstance(equivalent(opencl.parse(before), opencl.parse(after)), Different)


def test_rewrite_rules(opencl: Definition) -> None:
    assert isinstance(check_rule(opencl, "A:int32 << 33", "A:int32 << 1"), Same)
    assert isinstance(check_rule(opencl, "A:int32 << 33", "A:int32"), Different)


@pytest.mark.parametrize(
    "code",
    [
        # As in C: a comparison gives an int, everything converts by itself, and there are pointers.
        "int32 f(int32 a, int32 b) { return (a < b) + (a > b); }",
        "uint8 f(int32 a) { return a; }",
        "int32 f(int32 a) { if (a) { return 1; } return 0; }",
        "int32 f(int32 *p) { return *p; }",
    ],
)
def test_what_it_has_from_c(opencl: Definition, code: str) -> None:
    program = opencl.parse(code)
    assert isinstance(equivalent(program, program), Same)


def test_c_stays_as_it_is() -> None:
    c = Definition.builtin("tree", language="c")
    shifts = (FUNCTION.format("int32", body) for body in ("a << 1", "a << 33"))
    assert isinstance(equivalent(*map(c.parse, shifts)), Different)
