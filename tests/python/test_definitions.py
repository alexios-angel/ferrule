"""The definitions that come with Ferrule: how the languages differ, and what is refused."""

from functools import cache
from typing import Any

import pytest

from ferrule import Definition, Term

Data = tuple[object, ...]
NOTHING: Data = ("zeros", {})

load_tree = cache(lambda language: Definition.builtin("tree", language=language))


def run_tree(
    language: str,
    text: str,
    *arguments: tuple[int, int],
    memory: dict[int, bytes] | None = None,
    answers: tuple[tuple[int, int], ...] = (),
) -> str:
    """How a function ends. An argument is a number and its width."""
    tree = load_tree(language)
    return outcome(tree.run(tree.parse(text), program_input(arguments, memory, answers)).term)


def program_input(
    arguments: tuple[tuple[int, int], ...],
    memory: dict[int, bytes] | None = None,
    answers: tuple[tuple[int, int], ...] = (),
) -> Data:
    bits = [("bits", *argument) for argument in arguments]
    replies: list[Data] = [("answer", ("bits", *answer), {}, NOTHING) for answer in answers]
    return ("input", bits, ("zeros", memory or {}), replies, NOTHING)


def outcome(configuration: Term) -> str:
    (cell,) = configuration.findall("<k>")
    return str(cell.args[0])


UNORDERED = 'unspecified("the order in which the parts of an expression are worked out")'
# The same text can mean something else in each language.
DIFFERENCES = [
    ("int32 f(int32 a) { return a++ + a; }", [(5, 32)], UNORDERED, "returned(11p32)"),
    ("int32 f(int32 a) { return a + (a = 2); }", [(5, 32)], UNORDERED, "returned(7p32)"),
]


@pytest.mark.parametrize(("text", "arguments", "in_c", "elsewhere"), DIFFERENCES)
def test_only_some_languages_order_their_operands(
    text: str, arguments: list[tuple[int, int]], in_c: str, elsewhere: str
) -> None:
    for language in ("c", "c-wrapv", "cpp"):
        assert run_tree(language, text, *arguments) == in_c
    for language in ("rust", "java", "javascript"):
        assert run_tree(language, text, *arguments) == elsewhere


ASK = "extern 64 int32 ask(int32);\n"


@pytest.mark.parametrize(
    ("text", "ordered"),
    [
        ("int32 f(int32 a) { return ask(a) + ask(1); }", False),
        ("int32 f(int32 a) { return ask(a) + a; }", True),
        ("int32 f(int32 a) { return a > 0 && ask(a); }", True),
        ("int32 f(int32 a) { a = ask(a); return a; }", True),
        ("int32 f(int32 a) { a = a++; return a; }", False),
        ("int32 f(int32 a) { a += a = 1; return a; }", False),
        ("int32 f(int32 a) { return -(a++) + (a ? 1 : 2); }", False),
        ("int32 f(int32 a) { return ask((a = 1) + a); }", False),
        ("int32 f(int32 a) { int32* p = (int32*) 256; return *p + ask(a); }", False),
        ("int32 f(int32 a) { int32* p = (int32*) 256; *p = ask(a); return *p; }", True),
        ("int32 f(int32 a) { int32* p = (int32*) 256; return (*p = 1) + p[1]; }", False),
        ("int32 f(int32 a) { if (a++ + a) return 1; return 2; }", False),
    ],
)
def test_c_leaves_the_order_open(text: str, ordered: bool) -> None:
    end = run_tree("c", ASK + text, (5, 32), answers=((3, 32), (4, 32)))
    assert (end == UNORDERED) != ordered, end
    assert ordered == end.startswith("returned"), end


def test_the_side_of_an_assignment_that_comes_first() -> None:
    # The index is read before `i` changes in Java, and after that in C++ and Rust.
    text = "int32 f(int32 i) { int32* p = (int32*) 256; p[i] = i = 1; return p[1]; }"
    assert run_tree("c", text, (0, 32)) == UNORDERED
    assert run_tree("cpp", text, (0, 32)) == "returned(1p32)"
    text = "int32 f(int32 i) { i += (i = 10); return i; }"
    assert run_tree("java", text, (1, 32)) == "returned(11p32)"
    assert run_tree("cpp", text, (1, 32)) == "returned(20p32)"


@pytest.mark.parametrize(
    ("language", "text", "arguments", "end"),
    [
        # An update has a cast in it, and an assignment hasn't.
        ("java", "int8 f(int8 a) { a += 1; return a; }", [(127, 8)], "returned(128p8)"),
        ("java", "int8 f(int8 a) { a = a + 1; return a; }", [(1, 8)], "a conversion that java"),
        ("java", "int8 f() { int8 a = 5; return a; }", [], "returned(5p8)"),
        ("java", "int8 f() { int8 a = 500; return a; }", [], "a conversion that java"),
        ("java", "int32 f(int32 a) { return a >>> 28; }", [(-1, 32)], "returned(15p32)"),
        ("java", "int32 f(int32 a) { if (a) return 1; return 0; }", [(1, 32)], "a conversion"),
        ("java", "uint32 f(int32 a) { return (uint32) a; }", [(1, 32)], "a conversion that java"),
        ("java", "int32 f() { int32* p = (int32*) 8; return 0; }", [], "a conversion that java"),
        ("rust", "uint8 f(uint8 a) { return a + 200; }", [(100, 8)], "undefined"),
        ("rust", "uint8 f(uint8 a) { return a +% 200; }", [(100, 8)], "returned(44p8)"),
        ("rust", "int64 f(int32 a) { return a; }", [(1, 32)], "a conversion that rust"),
        ("rust", "int64 f(int32 a, int64 b) { return a + b; }", [(1, 32), (1, 64)], "an operator"),
        ("rust", "uint8 f(uint8 a) { return !a; }", [(1, 8)], "returned(254p8)"),
        ("c", "uint8 f(uint8 a) { return a +% 200; }", [(100, 8)], "an operator that c"),
        ("c", "uint32 f(uint32 a) { return !a; }", [(1, 32)], "returned(0p32)"),
        ("c", "int64 f() { return -2147483648 - 1; }", [], "returned(18446744071562067967p64)"),
        # The result of ~ is an int here, as its operand is, though the number is written the same.
        ("c", "int64 f() { return ~2147483647 - 1; }", [], "undefined"),
        ("java", "int32 f() { return -2147483648 - 1; }", [], "returned(2147483647p32)"),
        (
            "c",
            "int32 f(int32 a) { return a > 0 ? a : (uint32) 5 - 6 > 0; }",
            [(0, 32)],
            "returned(1",
        ),
        # The side that isn't taken makes the other one a float.
        (
            "c",
            "int64 f(int64 a) { return (a ? a : float(0p32)) == a - 1; }",
            [(2**10, 64)],
            "returned(0p64)",
        ),
        (
            "c",
            "int64 f(int64 a) { return (a ? a : float(0p32)) == a - 1; }",
            [(2**60, 64)],
            "returned(1p64)",
        ),
        (
            "javascript",
            "int32 f(int32 a) { return a * a | 0; }",
            [(2**31 - 1, 32)],
            "returned(0p32)",
        ),
        ("javascript", "int32 f(int32 a) { return a + 1; }", [(2**31 - 1, 32)], "a number that"),
        (
            "javascript",
            "int32 f(int32 a) { return a + 1 | 0; }",
            [(2**31 - 1, 32)],
            "returned(2147483648p32)",
        ),
        ("javascript", "int32 f(int32 a) { return a / 2; }", [(3, 32)], "a number that"),
        ("javascript", "int32 f(int32 a) { return a || 7; }", [(0, 32)], "returned(7p32)"),
        ("javascript", "int32 f(int32 a) { return a && 7; }", [(0, 32)], "returned(0p32)"),
        (
            "javascript",
            "int32 f(uint32 a) { return a >>> 1; }",
            [(2**32 - 2, 32)],
            "returned(2147483647p32)",
        ),
        ("javascript", "int32 f(int32 a) { return (int8) a; }", [(1, 32)], "a conversion that"),
    ],
)
def test_what_differs(language: str, text: str, arguments: list[tuple[int, int]], end: str) -> None:
    assert end in run_tree(language, text, *arguments)


@pytest.mark.parametrize(
    ("text", "end"),
    [
        ("int32 f() { int32 x; return x; }", 'undefined("the value of a variable'),
        ("int32 f() { ; }", 'unspecified("the result of a function that ends'),
        ("void f() { }", "returned"),
        ("int32 f() { int32 x = 1; { int32 x = 2; } return x; }", "a variable that hides"),
        ("int32 f() { { int32 x = 1; } { int32 x = 2; return x; } }", "returned(2p32)"),
        ("int32 f() { return unknown(1); }", "a call of a function that wasn't declared"),
        ("int32 f() { return ++*(int32*) 256 + 1; }", "returned(9p32)"),
        ("int32 f() { int32* p = (int32*) 256; return *p++ + 100 * *p; }", UNORDERED),
        ("int32 f() { int32* p = (int32*) 256; int32 x = *p++; return x + 100 * *p; }", "(807p32)"),
        ("int64 f() { int32* p = (int32*) 256; return p + 3 - p; }", "returned(3p64)"),
        ("bool f() { int32* p = (int32*) 256; return p != 0 && p < p + 1; }", "returned(1p8)"),
        (
            "int32 f() { int32 n = 0; do { n++; if (n == 3) continue; } while (n < 5); return n; }",
            "(5p",
        ),
        (
            "int32 f() { int32 n=0; while (1) { while (1) break; if (++n > 2) break; } return n;}",
            "(3p",
        ),
        (
            "int32 f() { int32 n=0; for (int8 i=0; i < 9; i++) { int8 k=i; n += k; } return n;}",
            "(36p",
        ),
        ("int32 f() { return indirect<int32>((int32*) 64)((int8) 5) + 1; }", "returned(43p32)"),
    ],
)
def test_statements(text: str, end: str) -> None:
    memory = {256: bytes([7, 0, 0, 0, 8, 0, 0, 0])}
    assert end in run_tree("c", text, memory=memory, answers=((42, 32),))


def test_a_tree_can_be_data() -> None:
    tree = load_tree("c")
    int32 = ("int32",)
    body = [
        ("at", 3, ("declare", int32, "x", ("add", "a", 1))),
        ("at", 4, ("if", ("lt", "x", 0), ("return", ("neg", "x")))),
        ("at", 5, ("return", ("call", "g", ["x", 2]))),
    ]
    function = tree.term(
        (
            "function",
            [("extern", 64, int32, "g", [int32, int32])],
            int32,
            "f",
            [("param", int32, "a")],
            ("block", body),
        )
    )
    text = """extern 64 int32 g(int32, int32);
    int32 f(int32 a) { @3 int32 x = a + 1; @4 if (x < 0) return -x; @5 return g(x, 2); }"""
    assert function == tree.parse(text)
    end = tree.run(function, program_input(((5, 32),), answers=((9, 32),))).term
    assert outcome(end) == "returned(9p32)"
    assert [str(cell) for cell in end.findall("<at>")] == ["<at> 5 </at>"]


def test_places_in_lists_are_named() -> None:
    tree = load_tree("c")
    with pytest.raises(TypeError, match=r"data\[1\]\[1\]: expected Stmt"):
        tree.term(("block", [("break",), ("int32",)]))


def pcode_function(*operations: Data, result: object = ("nothing",), pointer: int = 8) -> Data:
    """A function whose address to return to is in a register."""
    interface: Data = (
        "interface",
        [],
        result,
        ("register", 32, pointer),
        ("register", 200, pointer),
        0,
        [("register", 24, 8)],
    )
    return ("function", 0, {0: ("instruction", list(operations), 4)}, interface, {})


RETURN = ("RETURN", ("register", 200, 8))


@pytest.mark.parametrize(
    ("operations", "end"),
    [
        ([RETURN], "returned"),
        ([("COPY", ("register", 24, 1), ("const", 1, 1)), RETURN], "a register has changed"),
        (
            [("INT_ADD", ("register", 32, 8), ("register", 32, 8), ("const", 8, 8)), RETURN],
            "changed",
        ),
        ([("CALL", ("ram", 64, 8)), RETURN], "the interface of a function"),
        ([("BRANCH", ("ram", 64, 8))], "a jump out of the function"),
        ([], "a jump out of the function"),
        ([("CALLOTHER", [], 3, []), RETURN], "only this processor knows"),
        ([("BRANCH", ("const", 2, 4)), ("CALLOTHER", [], 3, []), RETURN], "returned"),
        (
            [("CBRANCH", ("const", 2, 4), ("const", 0, 1)), ("CALLOTHER", [], 3, []), RETURN],
            "only this",
        ),
        (
            [("INT_SDIV", ("register", 0, 4), ("const", 1, 4), ("const", 0, 4)), RETURN],
            "what this processor does",
        ),
    ],
)
def test_what_pcode_leaves_open(operations: list[Data], end: str) -> None:
    pcode = Definition.builtin("pcode")
    assert end in outcome(pcode.run(pcode_function(*operations), program_input(())).term)


def test_the_other_byte_order() -> None:
    high = ("COPY", ("register", 0, 1), ("ram", 256, 1))
    word = ("COPY", ("register", 0, 2), ("ram", 256, 2))
    back = ("RETURN", ("register", 200, 4))
    given = program_input((), memory={256: bytes([1, 2])})
    for endian, wanted in (("little", 0x0201), ("big", 0x0102)):
        pcode = Definition.builtin("pcode", endian=endian, pointer_size=4)
        ends = [
            outcome(pcode.run(pcode_function(op, back, result=op[1], pointer=4), given).term)
            for op in (high, word)
        ]
        assert ends == ["returned(1p8)", f"returned({wanted}p16)"]


def test_a_processor_can_divide_by_zero() -> None:
    pcode = Definition.builtin("pcode", division="zero")
    out = ("register", 0, 4)
    for left, right, wanted in ((7, 0, 0), (2**31, -1, 2**31), (-7, 2, 2**32 - 3)):
        divide = ("INT_SDIV", out, ("const", left, 4), ("const", right, 4))
        end = pcode.run(pcode_function(divide, RETURN, result=out), program_input(())).term
        assert outcome(end) == f"returned({wanted}p32)"


def test_a_processor_can_convert_a_float_that_is_too_large() -> None:
    out, large = ("register", 0, 4), ("const", 0x41E0000000000000, 8)  # 2^31
    convert = pcode_function(("FLOAT_TRUNC", out, large), RETURN, result=out)
    for conversion, wanted in (("smallest", f"returned({2**31}p32)"), (None, "unspecified(")):
        pcode = Definition.builtin("pcode", conversion=conversion)
        assert outcome(pcode.run(convert, program_input(())).term).startswith(wanted)


def test_a_definition_that_isnt_there() -> None:
    refused: list[tuple[dict[str, Any], str]] = [
        ({"name": "arm"}, 'no definition is called "arm"'),
        ({"name": "tree"}, "the tree needs a language="),
        ({"name": "tree", "language": "go"}, 'language="go" should be one of c, '),
        ({"name": "tree", "language": "c", "division": "traps"}, "division= is for p-code"),
        ({"name": "tree", "language": "c", "conversion": "smallest"}, "conversion= is for p-code"),
        ({"name": "pcode", "language": "c"}, "p-code has none"),
        ({"name": "pcode", "endian": "middle"}, "should be one of little, big"),
        ({"name": "pcode", "pointer_size": 3}, "pointer_size=3 should be 2, 4 or 8"),
        ({"name": "pcode", "division": "explodes"}, "should be one of traps, zero"),
    ]
    for wrong, message in refused:
        with pytest.raises(ValueError, match=message):
            Definition.builtin(**wrong)


def test_input_that_nothing_asks_for(imp: Definition) -> None:
    with pytest.raises(ValueError, match=r"no \$INPUT"):
        imp.run(imp.term(1), 5)
