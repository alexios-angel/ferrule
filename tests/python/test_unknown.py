"""Questions about programs whose input isn't known."""

import os
import signal
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import pytest

import ferrule
from ferrule import (
    Always,
    Definition,
    GaveUp,
    Limits,
    NotAlways,
    Same,
    Summary,
    Values,
    equivalent,
)

# True, but Z3 needs too many steps to find that out.
HARD = "uint64 f(uint64 a) { return a % 15 % 5 == a % 5; }"


@pytest.fixture(scope="module")
def pcode() -> Definition:
    return Definition.builtin("pcode")


@pytest.fixture(scope="module")
def c() -> Definition:
    return Definition.builtin("tree", language="c")


def test_a_condition_that_is_never_false(c: Definition) -> None:
    opaque = "uint32 f(uint32 a, uint32 b) { return (a * (a + 1) & 1) == 0 || b == 7; }"
    assert c.always(c.parse(opaque)) == Always()
    masked = "uint32 f(uint32 a, uint32 b) { return (a ^ b) + 2 * (a & b) == a + b; }"
    assert isinstance(c.always(c.parse(masked)), Always)


def test_an_input_that_makes_it_false(c: Definition) -> None:
    program = c.parse("uint32 f(uint32 a) { return a * 3 != 21; }")
    answer = c.always(program)
    assert isinstance(answer, NotAlways)
    assert str(c.run(program, answer.input).term.findall("<k>")[0].args[0]).startswith(
        "returned(0p"
    )


def test_what_isnt_defined_doesnt_count(c: Definition) -> None:
    divided = "int32 f(int32 a, int32 b) { return a / b * b + a % b == a; }"
    assert isinstance(c.always(c.parse(divided)), Always)
    # Without an input that returns, "always" would say nothing.
    never = c.always(c.parse("int32 f(int32 a) { return a / 0; }"))
    assert isinstance(never, GaveUp)
    assert "never returns" in never.reason


def jump(scale: int) -> tuple[object, ...]:
    index, target = ("unique", 0, 8), ("unique", 8, 8)
    operations = [
        ("INT_AND", index, ("register", 0, 8), ("const", 3, 8)),
        ("INT_MULT", index, index, ("const", scale, 8)),
        ("INT_ADD", target, index, ("const", 0x1000, 8)),
        ("BRANCHIND", target),
    ]
    return ("block", 0, {0: ("instruction", operations, 4)})


def test_the_targets_of_a_jump(pcode: Definition) -> None:
    target = ("unique", 8, 8)
    answer = pcode.values(jump(16), target)
    assert isinstance(answer, Values)
    assert list(answer.inputs) == [0x1000, 0x1010, 0x1020, 0x1030]
    for value, given in answer.inputs.items():
        end = pcode.run(("watch", jump(16), target), given).term.findall("<k>")[0]
        assert str(end.args[0]) == f"returned({value}p64)"
    few = pcode.values(jump(16), target, at_most=3)
    assert isinstance(few, GaveUp)
    assert "more than 3 values" in few.reason


def test_a_condition_in_a_block(pcode: Definition) -> None:
    flag, a = ("unique", 0, 1), ("register", 0, 4)
    block = ("block", 0, {0: ("instruction", [("INT_LESSEQUAL", flag, a, a)], 4)})
    assert isinstance(pcode.always(block, flag), Always)
    assert isinstance(pcode.always(block, ("register", 0, 4)), NotAlways)


def test_what_a_block_works_out(pcode: Definition) -> None:
    a, b = ("register", 0, 4), ("register", 8, 4)
    # Three times `xor` swaps two registers.
    swap = [("INT_XOR", to, a, b) for to in (a, b, a)]
    answer = pcode.summarize(("block", 0, {0: ("instruction", swap, 4)}))
    assert isinstance(answer, Summary)
    (case,) = answer.cases
    assert (case.when, case.end) == ("always", "returned")
    assert case.writes == {
        "register[0, 4]": "register[8, 4]",
        "register[8, 4]": "register[0, 4]",
    }


def test_a_limit_is_no_answer(c: Definition) -> None:
    hard = c.parse(HARD)
    steps = c.always(c.parse("uint32 f(uint32 a) { return a >= 0; }"), limits=Limits(steps=5))
    assert steps == GaveUp("the limit on steps was reached")
    # An answer that only the clock has cut short isn't kept for the next one who asks.
    timed = c.always(hard, limits=Limits(seconds=0.05))
    assert isinstance(timed, GaveUp)
    assert timed.timed_out
    first, second = c.always(hard), c.always(hard)
    assert isinstance(first, GaveUp)
    assert (first, first.timed_out) == (second, False)


def test_nobody_takes_an_answer_for_a_yes(c: Definition) -> None:
    program = c.parse("uint32 f(uint32 a) { return a; }")
    for answer in (c.always(program), c.values(program), c.summarize(program)):
        with pytest.raises(TypeError, match="true or false"):
            bool(answer)


def test_no_solver_is_no_answer(monkeypatch: pytest.MonkeyPatch, c: Definition) -> None:
    monkeypatch.setenv("FERRULE_Z3", "/there/is/no/z3")
    answer = c.always(c.parse("uint32 f(uint32 a) { return a * a != 3; }"))
    assert isinstance(answer, GaveUp)
    assert "Z3 doesn't run" in answer.reason


def test_questions_are_saved(tmp_path: Path, c: Definition) -> None:
    program = c.parse("uint32 f(uint32 a) { return a * a != 5; }")
    assert isinstance(c.always(program, save_queries=tmp_path / "z3"), Always)
    files = sorted((tmp_path / "z3").iterdir())
    assert files[0].name == "0001.smt2"
    for file in files:
        text = file.read_text()
        assert text.startswith("(set-logic QF_UFBVFP)")
        assert text.endswith("(check-sat)\n")


MORE = """requires "{tree}"
module MORE
  imports TREE
  rule (A %uBits B) %uBits C => A %uBits C
    requires B ==Bits 15p64 andBool C ==Bits 5p64 [{attributes}]
endmodule
"""


def test_an_answer_names_the_rules_that_nobody_proved(tmp_path: Path) -> None:
    file = tmp_path / "more.k"
    tree = Path(__file__).parents[2] / "definitions/tree.k"

    def load(attributes: str) -> Definition:
        file.write_text(MORE.format(tree=tree, attributes=attributes))
        return Definition.from_k(file)

    # Z3 can't prove this rule, so somebody has to vouch for it.
    more = load("simplification")
    refused = more.always(more.parse(HARD))
    assert isinstance(refused, GaveUp)
    assert f"{file}:4" in refused.reason
    more = load("simplification, trusted")
    assert more.always(more.parse(HARD)) == Always(trusted=(f"{file}:4",))
    # Once, although both sides use it.
    remainder = "uint64 f(uint64 a) {{ return a % 15 % 5{}; }}"
    pair = [more.parse(remainder.format(end)) for end in (" * 2", " << 1")]
    assert equivalent(*pair) == Same(trusted=(f"{file}:4",))


def test_the_same_question_is_answered_once(c: Definition) -> None:
    program = c.parse("uint32 f(uint32 a, uint32 b) { return a * b != 77777; }")
    first = c.always(program)
    began = time.perf_counter()
    assert all(c.always(program) == first for _ in range(100))
    assert time.perf_counter() - began < 0.1


def test_threads_ask_at_the_same_time(c: Definition) -> None:
    def ask(number: int) -> ferrule.Always | NotAlways | GaveUp:
        return c.always(c.parse(f"uint32 f(uint32 a) {{ return a * 2 != {number}; }}"))

    with ThreadPoolExecutor(4) as pool:
        answers = list(pool.map(ask, range(24)))
    for number, answer in enumerate(answers):
        assert isinstance(answer, Always if number % 2 else NotAlways)


@pytest.mark.skipif(os.name == "nt", reason="Windows has no such signals")
def test_ctrl_c_stops_a_question(c: Definition) -> None:
    body = "".join(f"p[x] = {n}; x = x * a + p[a * x]; " for n in range(9))
    program = c.parse(f"uint32 f(uint32 a, uint32* p) {{ uint32 x = a; {body} return x; }}")
    timer = threading.Timer(0.3, os.kill, (os.getpid(), signal.SIGINT))
    timer.start()
    began = time.monotonic()
    with pytest.raises(KeyboardInterrupt):
        c.summarize(program, limits=Limits(seconds=60))
    assert time.monotonic() - began < 5
