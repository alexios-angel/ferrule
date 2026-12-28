"""What Ferrule answers."""

from collections.abc import Mapping
from dataclasses import dataclass, field
from types import MappingProxyType
from typing import ClassVar, Literal, NoReturn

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
    """It holds for every input. For `always`, inputs without a result don't count."""


@dataclass(frozen=True)
class NotAlways(_Answer):
    """It doesn't hold for this input. The program was run on it."""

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
class Same(_Answer):
    """The proposed code does the same as the original wherever the original is defined.

    `assumed` has the facts that the caller vouched for.
    """

    same: ClassVar[Literal[True]] = True
    different: ClassVar[Literal[False]] = False
    gave_up: ClassVar[Literal[False]] = False

    assumed: tuple[str, ...] = ()


@dataclass(frozen=True)
class Place:
    """What one of two programs did at a difference.

    `at` is the address or line that its source gives for that place, if it gives any.
    """

    at: int | None
    did: str

    def __str__(self) -> str:
        """Say both in one line."""
        return self.did if self.at is None else f"{self.did} (at {self.at:#x})"


@dataclass(frozen=True)
class Where:
    """The first thing that two programs do differently."""

    what: str
    original: Place
    proposed: Place

    def __str__(self) -> str:
        """Say it in one line for each program."""
        return f"{self.what}\n  original: {self.original}\n  proposed: {self.proposed}"


@dataclass(frozen=True)
class Different(_Answer):
    """The programs do different things for this input. Both were run on it.

    For a rewrite rule, `types` has the types of its holes and variables, and `values` says what the
    code in each hole gives and what each variable has at the start.
    """

    same: ClassVar[Literal[False]] = False
    different: ClassVar[Literal[True]] = True
    gave_up: ClassVar[Literal[False]] = False

    input: Term
    where: Where
    types: Mapping[str, str] = field(default_factory=lambda: MappingProxyType({}), kw_only=True)
    values: Mapping[str, str] = field(default_factory=lambda: MappingProxyType({}), kw_only=True)
    assumed: tuple[str, ...] = field(default=(), kw_only=True)


@dataclass(frozen=True)
class Proved(_Answer):
    """The claim holds for every input, if the claims in `trusted` do."""


@dataclass(frozen=True)
class GaveUp(_Answer):
    """There is no answer, and `reason` says why.

    `timed_out` says that it was the clock, so another try can end in another way. For a claim,
    `configuration` is where the proof got stuck, and `conditions` what holds on the way there.
    """

    same: ClassVar[Literal[False]] = False
    different: ClassVar[Literal[False]] = False
    gave_up: ClassVar[Literal[True]] = True

    reason: str
    timed_out: bool = False
    configuration: Term | None = field(default=None, kw_only=True)
    conditions: tuple[str, ...] = field(default=(), kw_only=True)
