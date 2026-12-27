"""The worst mistake is to call two programs the same that differ. So Ferrule is asked about many
small ones, for which every input can be tried."""

import os
import random
from collections import Counter
from collections.abc import Sequence
from typing import Any

from ferrule import Different, GaveUp, Limits, Match, Same, Term, check_rule, equivalent
from small import (
    CALLS,
    WIDTHS,
    Effect,
    Input,
    Program,
    is_same,
    looping,
    pair,
    program,
    rule,
    small_tree,
    wrap,
)
from test_compilers import Data

PAIRS = int(os.environ.get("FERRULE_PAIRS", "300"))
LIMITS = Limits(seconds=20)


def as_term(given: Input) -> Term:
    """The input for a run."""
    tree = small_tree()
    arguments = [("bits", given.a, WIDTHS["int32"]), ("bits", given.b, WIDTHS["uint8"])]
    nothing: Data = ("zeros", {})
    answers: list[Data] = [
        ("answer", ("bits", answer, 128), {}, nothing) for answer in given.answers
    ]
    return tree.term(("input", arguments, nothing, answers, nothing))


def effect_of(term: Term, given: Term) -> Effect:
    """What a run in Ferrule gives."""
    end = small_tree().run(term, given).term
    first = parts(end.findall("<k>")[0].args[0])[0]
    if first.name == "undefined":
        return None
    assert first.name == "returned", str(first)
    calls = parts(end.findall("<calls>")[0].args[0])
    return tuple(signed(parts(call.args[1])[0]) for call in calls), signed(first.args[0])


def given_by(term: Term) -> Input:
    """The input that Ferrule reports. It leaves out answers that don't matter."""
    arguments, _, answers, _ = term.args
    a, b = parts(arguments)
    assert isinstance(b.value, int)
    found = [signed(answer.args[0]) for answer in parts(answers)]
    found += [0] * (CALLS - len(found))
    return Input(signed(a), b.value, tuple(found))


def parts(term: object) -> Sequence[Any]:
    """The items of a list or the arguments of a constructor."""
    assert isinstance(term, Term)
    return term.value if isinstance(term.value, list) else term.args


def signed(bits: Term) -> int:
    """The number that an `int32` with these bits is."""
    assert isinstance(bits.value, int)
    return wrap("int32", bits.value)


def test_a_run_gives_what_the_program_means() -> None:
    rng = random.Random(1)
    for _ in range(100):
        one = program(rng)
        term = small_tree().parse(one.text())
        for given, effect in rng.sample(list(one.effects().items()), 20):
            assert effect_of(term, as_term(given)) == effect, f"{one.text()} for {given}"


def ask(
    original: Program, proposed: Program, hints: Sequence[Match] = (), limits: Limits = LIMITS
) -> tuple[str, bool]:
    """Ferrule's answer, and whether it is right. A reported input must show a difference."""
    tree = small_tree()
    terms = [tree.parse(one.text()) for one in (original, proposed)]
    answer = equivalent(*terms, matching=hints, limits=limits)
    if isinstance(answer, Different):
        first, second = (one.effect(given_by(answer.input)) for one in (original, proposed))
        return "Different", first is not None and first != second
    return type(answer).__name__, is_same(original, proposed)


def test_no_pair_is_the_same_that_differs_for_some_input() -> None:
    rng = random.Random(int(os.environ.get("FERRULE_SEED", "0")))
    count: Counter[tuple[str, bool]] = Counter()
    for _ in range(PAIRS):
        original, proposed = pair(rng)
        answer, truth = ask(original, proposed)
        assert truth or answer == "GaveUp", f"{answer}:\n{original.text()}\n{proposed.text()}"
        count[answer, truth] += 1
    print(count)
    # A check that never says "same" or "different" would find nothing.
    assert count["Same", True] > PAIRS / 4 and count["Different", True] > PAIRS / 4


def guess(rng: random.Random) -> list[Match]:
    """Hints for the two loops. Many are wrong."""
    places = (
        [(1, 1), (2, 2)]
        if rng.random() < 0.7
        else rng.choice([[(1, 2), (2, 1)], [(2, 2)], [(1, 2)], [(1, 1), (2, 2), (1, 3)]])
    )
    variables = {}
    if rng.random() < 0.3:
        variables[rng.choice("abx")] = small_tree().parse(rng.choice("abx"), "Id")
    return [Match(*place, variables) for place in places]


def test_no_pair_with_a_loop_is_the_same_that_differs_for_some_input() -> None:
    rng = random.Random(int(os.environ.get("FERRULE_SEED", "0")))
    count: Counter[tuple[str, bool]] = Counter()
    for _ in range(PAIRS):
        original, proposed = pair(rng, looping)
        hints = guess(rng)
        answer, truth = ask(original, proposed, hints, Limits(seconds=2))
        texts = f"{original.text()}\n{proposed.text()}\n{hints}"
        assert truth or answer == "GaveUp", f"{answer}:\n{texts}"
        count[answer, truth] += 1
    print(count)
    assert count["Same", True] > PAIRS / 10 and count["Different", True] > PAIRS / 10


def test_no_rule_is_right_that_fails_for_some_values() -> None:
    rng = random.Random(int(os.environ.get("FERRULE_SEED", "0")))
    count: Counter[str] = Counter()
    reasons: Counter[str] = Counter()
    for _ in range(PAIRS):
        before, after = rule(rng)
        texts = before.text(), after.text()
        # Without side effects, the values say everything.
        holes = [hole for hole in "ABX" if f"{hole}:" in "".join(texts)]
        requires = ", ".join(f"pure({hole}), total({hole})" for hole in holes)
        answer = check_rule(small_tree(), *texts, requires=requires, limits=LIMITS)
        if isinstance(answer, GaveUp):
            reasons[answer.reason] += 1
        count[type(answer).__name__] += 1
        if isinstance(answer, Same):
            results = zip(before.results(), after.results(), strict=True)
            assert all(old is None or old == new for old, new in results), texts
    print(count, reasons)
    assert count["Same"] > PAIRS / 10 and count["Different"] > PAIRS / 4
