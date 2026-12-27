"""What Ferrule says about a program whose input isn't known."""

from collections.abc import Mapping
from dataclasses import dataclass, field
from typing import NoReturn

from ferrule._native import Term


@dataclass(frozen=True, kw_only=True)
class _Answer:
    """The base of every answer.

    `trusted` names the simplification rules that the answer relies on without a proof, because
    their author vouches for them.
    """

    trusted: tuple[str, ...] = field(default=(), repr=False)

    def __bool__(self) -> NoReturn:
        """Refuse, because `if answer:` would take "gave up" for a yes."""
        raise TypeError("an answer isn't true or false; use match or isinstance")


@dataclass(frozen=True)
class Always(_Answer):
    """The result is true for every input for which there is one."""


@dataclass(frozen=True)
class NotAlways(_Answer):
    """The result is false for this input. The program was run on it."""

    input: Term


@dataclass(frozen=True)
class Values(_Answer):
    """Every value that the result can have, with an input for each. The program was run on them."""

    inputs: Mapping[int, Term]


@dataclass(frozen=True)
class Case:
    """What a program does for some of its inputs.

    `when` says for which, `end` how it ends, `calls` what it calls, the first call first, and
    `writes` what it leaves in registers and memory. The arguments are called `a0`, `a1` and so on,
    and `r0` is what the first call gives.
    """

    when: str
    end: str
    calls: tuple[str, ...]
    writes: Mapping[str, str]


@dataclass(frozen=True)
class Summary(_Answer):
    """What a program does. Exactly one of the cases fits each input."""

    cases: tuple[Case, ...]


@dataclass(frozen=True)
class GaveUp(_Answer):
    """There is no answer, and `reason` says why.

    `timed_out` says that it was the clock, so another try can end in another way.
    """

    reason: str
    timed_out: bool = False
