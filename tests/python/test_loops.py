"""Loops that go on for as long as the input says, which need a hint about where they meet."""

import re

import pytest

import x86
from ferrule import Definition, Different, GaveUp, Limits, Match, Same, equivalent
from test_compilers import Functions, load_tree
from test_equivalence import LOOPS, answer_to, is_real

LIMITS = Limits(seconds=60)
# Where the loops of the functions are in the machine code.
PLACES = {
    "sum_to": 0x440E28,
    "count_bits": 0x440E60,
    "greatest_divisor": 0x440E80,
    "length": 0x440EB0,
    "sum_array": 0x440EE8,
}
HERE = [Match(1, 1)]
BOTH = [Match(1, 1), Match(2, 2)]

RIGHT = {
    "a test at the end": (
        """uint32 f(uint32 n) {
             uint32 s = 0; if (n != 0) @ 1 do { s += n; n--; } while (n != 0); return s;
           }""",
        """uint32 f(uint32 n) {
             uint32 s = 0; if (n > 0) { @ 1 do { s = n + s; } while (--n); } return s;
           }""",
        HERE,
    ),
    "a product as a sum": (
        """uint32 f(uint32 n) {
             uint32 s = 0; @ 1 for (uint32 i = 0; i < n; i++) s ^= i * 12; return s;
           }""",
        """uint32 f(uint32 n) {
             uint32 s = 0; uint32 t = 0;
             @ 1 for (uint32 i = 0; i < n; i++) { s ^= t; t += 12; } return s;
           }""",
        HERE,
    ),
    "a pointer as an index": (
        "void f(int32* p, uint32 n) { @ 1 for (uint32 i = 0; i < n; i++) p[i] = 7; }",
        "void f(int32* p, uint32 n) { uint32 i = 0; @ 1 while (i < n) { *p = 7; p++; i++; } }",
        HERE,
    ),
    "calls": (
        """extern 4096 int32 ask(int32);
           int32 f(int32 a) { int32 n = 0; @ 1 while (a != 0) { a = ask(a); n++; } return n; }""",
        """extern 4096 int32 ask(int32);
           int32 f(int32 a) { int32 n = 1; @ 1 while (a) { n++; a = ask(a); } return n - 1; }""",
        HERE,
    ),
    "a loop in a loop": (
        """uint32 f(uint32 n, uint32 m) {
             uint32 s = 0;
             @ 1 for (uint32 i = 0; i < n; i++) @ 2 for (uint32 j = 0; j < m; j++) s += i ^ j;
             return s;
           }""",
        """uint32 f(uint32 n, uint32 m) {
             uint32 s = 0; uint32 i = 0;
             @ 1 while (i < n) { uint32 j = 0; @ 2 while (j < m) { s = (j ^ i) + s; j++; } i++; }
             return s;
           }""",
        BOTH,
    ),
    "one loop after another": (
        """uint32 f(uint32 n) {
             uint32 s = 0; @ 1 while (s < n) s += 3; @ 2 while (s > n) s -= 2; return s;
           }""",
        """uint32 f(uint32 n) {
             uint32 s = 0; @ 1 while (!(s >= n)) s = s + 3; @ 2 while (n < s) s = s - 2; return s;
           }""",
        BOTH,
    ),
    "a way out in the middle": (
        """uint32 f(uint8* p, uint32 n) {
             @ 1 for (uint32 i = 0; i < n; i++) if (p[i] == 9) return i; return n;
           }""",
        """uint32 f(uint8* p, uint32 n) {
             uint32 i = 0; @ 1 while (i < n) { if (p[i] == 9) break; i++; }
             return i < n ? i : n;
           }""",
        HERE,
    ),
}


@pytest.mark.parametrize("what", RIGHT)
def test_loops_that_are_the_same(what: str) -> None:
    before, after, hints = RIGHT[what]
    answer = answer_to(before, after, matching=hints, limits=LIMITS)
    assert isinstance(answer, Same), str(answer)


# With wrapping numbers all of them are the same. In C, it isn't known that the other sums fit.
FROM_GCC = [(name, "c-wrapv") for name in sorted(LOOPS)]
FROM_GCC += [("greatest_divisor", "c"), ("sum_array", "c")]


@pytest.mark.parametrize(("name", "language"), FROM_GCC)
def test_loops_from_gcc(name: str, language: str) -> None:
    pcode = Definition.builtin("pcode", division="traps", conversion="smallest")
    tree = load_tree(language)
    ours = Functions(pcode, tree)
    text = re.sub(r"\b(for|while) \(", r"@ 1 \1 (", ours.externs + ours.functions[name].text)
    # With 32 bits, the count is wrong for a string of 2 GiB.
    text = text.replace("int32 n = 0; @ 1 while (s[n]", "int64 n = 0; @ 1 while (s[n]")
    original, hints = ours.programs[name][pcode], [Match(PLACES[name], 1)]
    answer = equivalent(
        original, tree.parse(text), matching=hints, assume=["private_frame"], limits=LIMITS
    )
    assert isinstance(answer, Same), str(answer)


# What goes wrong, where the text of the proposed program above is changed, and how.
WRONG = [
    ("a test at the end", "s = n + s", "s = n | s"),
    ("a test at the end", "return s", "return s + n * 2 + (s == 10)"),
    ("a product as a sum", "t += 12", "t += 13"),
    ("a product as a sum", "t = 0", "t = 12"),
    ("a product as a sum", "i < n", "i <= n"),
    ("a pointer as an index", "i < n", "i + 1 < n"),
    ("a pointer as an index", "*p = 7", "*p = i + 7"),
    ("calls", "a = ask(a)", "a = ask(a + (n > 3))"),
    ("calls", "n = 1", "n = 0"),
    ("a loop in a loop", "j = 0", "j = 1"),
    ("a loop in a loop", "(j ^ i)", "(j | i)"),
    ("one loop after another", "s = s - 2", "s = s - 1"),
    ("a way out in the middle", "== 9", "== 8"),
]


@pytest.mark.parametrize(("what", "old", "new"), WRONG)
def test_loops_with_a_mistake(what: str, old: str, new: str) -> None:
    before, after, hints = RIGHT[what]
    assert after.count(old) == 1
    tree = load_tree("c-wrapv")
    programs = tree.parse(before), tree.parse(after.replace(old, new))
    answer = equivalent(*programs, matching=hints, limits=LIMITS)
    assert isinstance(answer, Different) and is_real(answer, *programs), str(answer)


# These need more than Ferrule can do, and for the first two, nobody could show an input.
NOT_SETTLED = [
    # Without the test, it goes on for 2^32 rounds, and only for the number 0.
    (RIGHT["a test at the end"][0], RIGHT["a test at the end"][1].replace("if (n > 0)", ""), ""),
    # The difference shows after 1,000 rounds.
    (
        RIGHT["a test at the end"][0],
        RIGHT["a test at the end"][1].replace("return s", "return s + (s == 500500)"),
        "",
    ),
    # The two answers differ by this number for hardly anybody who tries it.
    (
        """extern 4096 uint32 ask(uint32); extern 8192 void tell(uint32);
           void f(uint32 n) {
             uint32 x = ask(1); @ 1 while (n) { if (ask(2) == (x ^ 123456)) tell(3); n--; }
           }""",
        """extern 4096 uint32 ask(uint32); extern 8192 void tell(uint32);
           void f(uint32 n) { uint32 x = ask(1); @ 1 while (n) { ask(2); n--; } }""",
        "the calls in a loop",
    ),
    # The first one gets to its loop once more than the second one.
    (
        "uint32 f(uint32 n) { uint32 s = 0; @ 1 while (n != 0) { s += n; n--; } return s; }",
        RIGHT["a test at the end"][1],
        "",
    ),
    (
        "extern 4096 void tell(int32); void f(int32 a) { @ 1 while (true) tell(a); }",
        "extern 4096 void tell(int32); void f(int32 a) { @ 1 while (1) { tell(a); } }",
        "never ends",
    ),
    # Whether the sum fits depends on how many rounds there are.
    (
        """int32 f(uint8 n) {
             int32 s = 0; @ 1 while (n) { s = (int32) ((uint32) s + 1); n--; } return s;
           }""",
        "int32 f(uint8 n) { int32 s = 0; @ 1 while (n) { ++s; n--; } return s; }",
        "",
    ),
]


@pytest.mark.parametrize(("before", "after", "reason"), NOT_SETTLED)
def test_what_isnt_settled_is_not_the_same(before: str, after: str, reason: str) -> None:
    answer = answer_to(before, after, "c", matching=HERE, limits=LIMITS)
    assert isinstance(answer, GaveUp) and reason in answer.reason, str(answer)


@pytest.mark.parametrize(
    ("hints", "reason"),
    [
        ([Match(1, 2)], ""),
        ([Match(2, 1)], ""),
        ([Match(1, 2), Match(2, 1)], ""),
        ([Match(1, 1), Match(2, 1)], "two hints name the same place"),
        ([Match(1, 1, {"nowhere": 3}), Match(2, 2)], "a hint can't be used"),
        ([Match(1, 1, {"i": "nobody"}), Match(2, 2)], "a hint can't be used"),
        ([Match(1, 1, {"i +": "i"}), Match(2, 2)], "a hint can't be used"),
        ([Match(1, 1), Match(1, 2)], "two hints name the same place"),
    ],
)
def test_a_wrong_hint_only_leads_to_gave_up(hints: list[Match], reason: str) -> None:
    before, after, _ = RIGHT["a loop in a loop"]
    answer = answer_to(before, after, matching=hints, limits=Limits(seconds=5))
    assert isinstance(answer, GaveUp) and reason in answer.reason, str(answer)


def test_a_hint_about_the_wrong_variable_proves_nothing_wrong() -> None:
    before, after, _ = RIGHT["a product as a sum"]
    for names in ({"t": "s"}, {"s": "i"}, {"t": "n", "i": "s"}, {"i": "i"}):
        assert not answer_to(before, after, matching=[Match(1, 1, names)], limits=LIMITS).different
        wrong = after.replace("t += 12", "t += 13")
        assert not answer_to(before, wrong, matching=[Match(1, 1, names)], limits=LIMITS).same


# 5 goes to the stack, and 7 to each place from 408 bytes below on. The 100th is where the 5 is.
WALK = """00401000 <walk>:
  401000:	mov    DWORD PTR [rsp-0x8],0x5
  401008:	lea    rax,[rsp-0x198]
  401010:	test   edi,edi
  401012:	je     401024 <walk+0x24>
  401014:	mov    DWORD PTR [rax],0x7
  40101a:	add    rax,0x4
  40101e:	sub    edi,0x1
  401021:	jne    401014 <walk+0x14>
  401024:	mov    eax,{}
  401028:	ret
"""


def test_a_walk_through_the_stack_isnt_settled() -> None:
    pcode = Definition.builtin("pcode")
    own = x86.interface([(4, False)], (4, False))
    before, after = (
        pcode.term(x86.function(WALK.format(result), own, {}))
        for result in ("DWORD PTR [rsp-0x8]", "0x5")
    )
    hints = [Match(0x401014, 0x401014)]
    answer = equivalent(
        before, after, matching=hints, assume=["private_frame"], limits=Limits(seconds=10)
    )
    assert not isinstance(answer, Same)
