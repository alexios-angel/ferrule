"""Ferrule tells right code from wrong: p-code of what gcc makes of a function, against its C."""

import signal
import threading
from collections.abc import Collection
from typing import Any

import pytest

import x86
from cases import FOLDER
from ferrule import (
    Definition,
    Different,
    GaveUp,
    Limits,
    Match,
    Same,
    Term,
    check_rule,
    equivalent,
)
from test_compilers import Functions, ending, load_tree

LOOPS = {"sum_to", "count_bits", "greatest_divisor", "length", "sum_array"}
# C doesn't define these for every input, and the machine code does something for all of them.
UNDEFINED_ANYWAY = {"quotient", "shift_by", "to_int"}
SIGNED_OVERFLOW = {
    "add",
    "twice_plus",
    "absolute",
    "load_sum",
    "add_to",
    "call_once",
    "call_twice",
    "call_last",
}
LIMITS = Limits(seconds=30)
type Answer = Same | Different | GaveUp


@pytest.fixture(scope="module")
def pcode() -> Definition:
    return Definition.builtin("pcode", division="traps", conversion="smallest")


@pytest.fixture(scope="module", params=["c", "c-wrapv"])
def language(request: pytest.FixtureRequest) -> str:
    assert isinstance(request.param, str)
    return request.param


def is_real(answer: Different, original: Term, proposed: Term) -> bool:
    """Runs both programs on the reported input, apart from the comparison."""
    ends = [one.definition.run(one, answer.input).term for one in (original, proposed)]
    first, second = map(ending, ends)
    cells = ("<memory>", "<calls>")
    shown = [[str(end.findall(cell)[0].args[0]) for cell in cells] for end in ends]
    returned = str(first).startswith("returned")
    return returned and (str(first) != str(second) or shown[0] != shown[1])


def test_functions_that_are_the_same(pcode: Definition, language: str) -> None:
    tree = load_tree(language)
    ours = Functions(pcode, tree)
    different = UNDEFINED_ANYWAY | (SIGNED_OVERFLOW if language == "c" else set())
    wrong = {}
    names = ours.programs.keys() - LOOPS
    for name in sorted(names):
        original, proposed = ours.programs[name][pcode], ours.programs[name][tree]
        answer = equivalent(original, proposed, assume=["private_frame"], limits=LIMITS)
        if name not in different:
            is_right = isinstance(answer, Same)
        else:
            # The input has to be one for which C says nothing.
            is_right = (
                isinstance(answer, Different)
                and answer.where.what.startswith("undefined")
                and is_real(answer, original, proposed)
            )
        if not is_right:
            wrong[name] = str(answer)
    assert not wrong
    assert len(names) == 55


def mistakes() -> dict[str, tuple[str, str]]:
    """What is right and what is wrong in a function."""
    lines = (FOLDER / "mistakes.txt").read_text().splitlines()[1:]
    parts = (line.partition(": ") for line in lines)
    codes = {name: rest.partition(" =>") for name, _, rest in parts}
    return {name: (old, new.strip()) for name, (old, _, new) in codes.items()}


def test_functions_with_a_mistake(pcode: Definition) -> None:
    tree = load_tree("c-wrapv")
    ours = Functions(pcode, tree)
    missed = {}
    for name, (old, new) in mistakes().items():
        text = ours.functions[name].text
        assert text.count(old) == 1, name
        original = ours.programs[name][pcode]
        proposed = tree.parse(ours.externs + text.replace(old, new))
        answer = equivalent(original, proposed, assume=["private_frame"], limits=LIMITS)
        if not (isinstance(answer, Different) and is_real(answer, original, proposed)):
            missed[name] = str(answer)
    assert not missed
    assert len(mistakes()) >= 50


# Mistakes that show for so few inputs that random ones hardly ever find them.
RARE = {
    "a truncated comparison": (
        "bool f(uint64 a, uint64 b) { return a == b; }",
        "bool f(uint64 a, uint64 b) { return (uint32) a == (uint32) b; }",
    ),
    "a wrong digit in a constant": (
        "int32 f(uint32 a) { if (a == 305419896) return 1; return 0; }",
        "int32 f(uint32 a) { if (a == 305419897) return 1; return 0; }",
    ),
    "a scrambled password check": (
        "bool f(uint32 a) { return (a ^ 1515870810) * (uint32) 2654435761 == 3735928559; }",
        "bool f(uint32 a) { return (a ^ 1515870810) * (uint32) 2654435761 == 3735928558; }",
    ),
    "a file header": (
        "int32 f(uint32* p) { if (*p == 1179403647) return 1; return 0; }",
        "int32 f(uint32* p) { if (*p == 1179403648) return 1; return 0; }",
    ),
    "a rare pair": (
        "bool f(uint32 a, uint32 b) { return a > b && a - b == 123456789; }",
        "bool f(uint32 a, uint32 b) { return a - b == 123456789; }",
    ),
    "two conditions": (
        "void f(int32 a, int32 b) { if (a == 1000 && b == 77777) ask(1); else ask(2); }",
        "void f(int32 a, int32 b) { if (a == 1000 && b == 77778) ask(1); else ask(2); }",
    ),
    "an xor of two numbers": (
        "bool f(uint64 a, uint64 b) { return (a ^ b) == 81985529216486895; }",
        "bool f(uint64 a, uint64 b) { return 0; }",
    ),
    "a branch that is hidden": (
        "uint32 f(uint32 a) { uint32 h = a ^ a >> 16; h = h * 73244475; h = h ^ h >> 16; "
        "if (h == 195948557) return 0; return a; }",
        "uint32 f(uint32 a) { return a; }",
    ),
    "overlapping memory": (
        "uint32 f(uint32* p, uint8* q) { *p = 0; *q = 1; return *p; }",
        "uint32 f(uint32* p, uint8* q) { *p = 0; *q = 1; return (uint8*) p == q; }",
    ),
    "a sum that just fits": (
        "bool f(uint32 a, uint32 b) { return (uint64) a + b > 4294967295; }",
        "bool f(uint32 a, uint32 b) { return (uint64) a + b > 4294967296; }",
    ),
    "a sign that is lost": (
        "int64 f(int32 a, int32 b) { return (int64) a * b; }",
        "int64 f(int32 a, int32 b) { return (int64) a * (uint32) b; }",
    ),
}


@pytest.mark.parametrize("what", RARE)
def test_a_mistake_that_seldom_shows(what: str) -> None:
    tree = load_tree("c-wrapv")
    extern = "extern 4096 int32 ask(int32);\n"
    original, proposed = (tree.parse(extern + text) for text in RARE[what])
    answer = equivalent(original, proposed, limits=LIMITS)
    assert isinstance(answer, Different) and is_real(answer, original, proposed), str(answer)


def test_loops_that_end_soon_are_followed_to_their_end(pcode: Definition) -> None:
    tree = load_tree("c-wrapv")
    ours = Functions(pcode, tree)
    for name in ("count_bits", "sum_array", "sum_to"):
        programs = ours.programs[name]
        answer = equivalent(programs[pcode], programs[tree], limits=Limits(seconds=60))
        assert isinstance(answer, Same), f"{name}: {answer}"
    # This one goes on for as long as the string does.
    programs = ours.programs["length"]
    answer = equivalent(programs[pcode], programs[tree], limits=Limits(seconds=1))
    assert isinstance(answer, GaveUp)


def answer_to(before: str, after: str, language: str = "c-wrapv", **more: Any) -> Answer:  # noqa: ANN401
    """Compares two functions in C."""
    tree = load_tree(language)
    return equivalent(tree.parse(before), tree.parse(after), **more)


STORE = "int32 f(int32* p, int32* q) {{ *p = 1; {} }}"


def test_facts_are_named_in_the_answer() -> None:
    wrong: Collection[Any] = ["no_aliasing"]
    with pytest.raises(ValueError, match="there is no fact 'no_aliasing', only private_frame"):
        answer_to("int32 f() { return 1; }", "int32 f() { return 1; }", assume=wrong)
    before, after = STORE.format("return 2;"), STORE.format("if (p == 0) return 3; return 2;")
    different = answer_to(before, after)
    assert isinstance(different, Different) and different.assumed == ()
    same = answer_to(before, after, assume=["null_unmapped"])
    assert isinstance(same, Same) and same.assumed == ("null_unmapped",)


# 5 goes to the stack, a function is called, and the result is what the stack has then.
FRAME = """00401000 <frame>:
  401000:	sub    rsp,0x18
  401004:	mov    DWORD PTR [rsp+0xc],0x5
  40100c:	{}
  401011:	call   402000 <callee>
  401016:	mov    eax,{}
  40101a:	add    rsp,0x18
  40101e:	ret
"""


@pytest.mark.parametrize(
    ("argument", "wanted"), [("lea    rdi,[rsp+0xc]", Different), ("mov    edi,0x7", Same)]
)
def test_a_callee_changes_the_frame_only_through_a_pointer(
    pcode: Definition, argument: str, wanted: type[Answer]
) -> None:
    own, callee = x86.interface([], (4, False)), x86.interface([(8, False)], None)
    before, after = (
        pcode.term(x86.function(FRAME.format(argument, result), own, {0x402000: callee}))
        for result in ("DWORD PTR [rsp+0xc]", "0x5")
    )
    answer = equivalent(before, after, assume=["private_frame"], limits=LIMITS)
    assert isinstance(answer, wanted), str(answer)
    assert not equivalent(before, after, limits=LIMITS).same


def test_an_answer_is_neither_true_nor_false() -> None:
    answer = answer_to("int32 f() { return 1; }", "int32 f() { return 2; }")
    with pytest.raises(TypeError):
        bool(answer)
    assert "returned(1p32)" in str(answer) and "returned(2p32)" in str(answer)


def test_the_same_question_is_answered_once() -> None:
    before, after = STORE.format("return *q;"), STORE.format("*q = *q; return *q;")
    first = answer_to(before, after)
    assert answer_to(before, after) is first
    assert answer_to(before, after, limits=Limits(seconds=9)) is not first
    # Another try can end in another way, so this one isn't remembered.
    hurried = Limits(seconds=0.000001)
    answers = [answer_to(before, after, limits=hurried) for _ in range(2)]
    assert all(isinstance(answer, GaveUp) and answer.timed_out for answer in answers)
    assert answers[0] is not answers[1]


def test_wrong_hints_dont_make_it_the_same() -> None:
    hints = [Match(original=1, proposed=2, variables={"x": ("register", 0, 4)})]
    before, after = "int32 f(int32 a) { return a; }", "int32 f(int32 a) { return a + 1; }"
    assert isinstance(answer_to(before, after, matching=hints), Different)


def test_ctrl_c_stops_a_comparison() -> None:
    text = "int32 f(uint8* s) { int32 n = 0; while (s[n] != 0) n++; return n; }"
    timer = threading.Timer(0.5, signal.raise_signal, [signal.SIGINT])
    timer.start()
    with pytest.raises(KeyboardInterrupt):
        answer_to(text, text, limits=Limits(seconds=60))


# A rewrite rule, its condition, and the languages in which it is right.
RULES = [
    ("A:int32 * 2", "A:int32 << 1", "", {"c-wrapv", "cpp", "rust", "java"}),
    ("A:int32 / 2", "A:int32 >> 1", "", set()),
    ("A:int32 / 2", "A:int32 >> 1", "A >= 0, pure(A)", {"c", "c-wrapv", "cpp", "rust", "java"}),
    (
        "A:int32 + B:int32",
        "B:int32 + A:int32",
        "pure(A), pure(B)",
        {"c", "c-wrapv", "cpp", "rust", "java"},
    ),
    ("A:int32 + 1 > A:int32", "true", "pure(A), total(A)", {"c", "cpp", "rust"}),
]


@pytest.mark.parametrize("name", ["c", "c-wrapv", "cpp", "rust", "java"])
@pytest.mark.parametrize(("before", "after", "requires", "right"), RULES)
def test_a_rule_is_checked_for_each_language(
    name: str, before: str, after: str, requires: str, right: set[str]
) -> None:
    answer = check_rule(load_tree(name), before, after, requires=requires, limits=LIMITS)
    assert isinstance(answer, Same if name in right else Different), str(answer)


def test_the_example_of_the_readme(pcode: Definition) -> None:
    tree = Definition.builtin("tree", language="c")
    ours = Functions(pcode, tree)
    original, proposed = (ours.programs["add"][one] for one in (pcode, tree))
    hints: list[Match] = []
    answer = equivalent(
        pcode.term(original), tree.term(proposed), matching=hints, limits=Limits(seconds=2)
    )
    assert answer.different
    assert "signed overflow" in str(answer.where) and str(answer.input).startswith("input(")
    before, after, condition = "A:int32 % 8", "A:int32 & 7", "A >= 0, pure(A)"
    assert check_rule(tree, before, after, requires=condition).same
    assert check_rule(tree, before, after).different
