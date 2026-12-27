"""Compares programs, checks rewrite rules, and remembers the answers."""

from collections.abc import Collection, Mapping, Sequence
from dataclasses import dataclass, field, replace
from functools import lru_cache
from pathlib import Path
from typing import Literal, get_args

from ferrule._answers import Different, GaveUp, Same
from ferrule._limits import Limits
from ferrule._native import Definition, Term, check, compare

type Fact = Literal["private_frame", "null_unmapped"]
"""Something that the caller vouches for, because Ferrule can't know it."""

FACTS = get_args(Fact.__value__)


@dataclass(frozen=True)
class Match:
    """A hint for a loop: the same point in both programs, each by its address or line.

    `variables` says which variable of the proposed program is which register or stack slot of the
    original there. A wrong hint can only lead to "gave up".
    """

    original: int
    proposed: int
    variables: Mapping[str, object] = field(default_factory=dict)


class _TimedOut(Exception):
    """Carries an answer past the cache, because another try can end in another way."""

    def __init__(self, answer: GaveUp) -> None:
        self.answer = answer


def equivalent(
    original: Term,
    proposed: Term,
    *,
    matching: Sequence[Match] = (),
    assume: Collection[Fact] = (),
    limits: Limits | None = None,
    save_queries: str | Path | None = None,
) -> Same | Different | GaveUp:
    """Whether the proposed program does the same as the original.

    "Same" has a direction. For every input for which the original is defined, the proposed program
    has the same result, the same calls in the same order, and writes the same bytes where a caller
    can see them. `matching` has hints for loops.

    `assume` names facts that you vouch for. With `"private_frame"`, no pointer from outside points
    into the function's own stack frame. With `"null_unmapped"`, nothing can be read or written at
    address 0. `save_queries` is a folder that gets every question to Z3.
    """
    # A loop that needs hints gives "gave up" so far, with hints and without.
    del matching
    if unknown := set(assume) - set(FACTS):
        raise ValueError(f"there is no fact {min(unknown)!r}, only {', '.join(FACTS)}")
    facts = tuple(fact for fact in FACTS if fact in assume)
    if save_queries is not None:
        return _compare(original, proposed, facts, limits, Path(save_queries))
    try:
        return _remembered(original, proposed, facts, limits)
    except _TimedOut as error:
        return error.answer


def check_rule(
    definition: Definition,
    before: Term | str,
    after: Term | str,
    *,
    requires: Term | str = "",
    limits: Limits | None = None,
    save_queries: str | Path | None = None,
) -> Same | Different | GaveUp:
    """Whether the code after a rewrite rule can stand wherever the code before it can.

    A str is code in the language. In the tree, `A:Exp` and `S:Stmt` stand for any expression and
    any statement, and `A:int32` for an expression with this type. `requires` has the conditions,
    with commas between them.
    """
    try:
        cases = definition.ruleCases
    except AttributeError:
        raise ValueError("this definition doesn't say how to check rewrite rules") from None
    code = zip((before, after, requires), cases.sorts, strict=True)
    rule = cases(
        *(definition.parse(part, sort) if isinstance(part, str) else part for part, sort in code)
    )
    if save_queries is not None:
        return check(rule, limits=limits, save_queries=Path(save_queries))
    try:
        return _remembered_rule(rule, limits)
    except _TimedOut as error:
        return error.answer


def _compare(
    original: Term,
    proposed: Term,
    facts: tuple[str, ...],
    limits: Limits | None,
    save_queries: Path | None = None,
) -> Same | Different | GaveUp:
    answer = compare(
        original,
        proposed,
        private_frame="private_frame" in facts,
        null_unmapped="null_unmapped" in facts,
        limits=limits,
        save_queries=save_queries,
    )
    return answer if isinstance(answer, GaveUp) else replace(answer, assumed=facts)


def _or_timed_out(answer: Same | Different | GaveUp) -> Same | Different | GaveUp:
    if isinstance(answer, GaveUp) and answer.timed_out:
        raise _TimedOut(answer)
    return answer


@lru_cache(maxsize=4096)
def _remembered(
    original: Term, proposed: Term, facts: tuple[str, ...], limits: Limits | None
) -> Same | Different | GaveUp:
    return _or_timed_out(_compare(original, proposed, facts, limits))


@lru_cache(maxsize=4096)
def _remembered_rule(rule: Term, limits: Limits | None) -> Same | Different | GaveUp:
    return _or_timed_out(check(rule, limits=limits, save_queries=None))
