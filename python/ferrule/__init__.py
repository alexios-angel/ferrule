"""Runs programs with the rules of their language, and checks what they mean."""

from ferrule._answers import (
    Always,
    Case,
    Different,
    GaveUp,
    NotAlways,
    Place,
    Proved,
    Same,
    Summary,
    Values,
    Where,
)
from ferrule._equivalence import Fact, Match, check_rule, equivalent
from ferrule._errors import (
    DefinitionError,
    Error,
    LimitError,
    UndefinedError,
    UnknownError,
    UnsupportedError,
)
from ferrule._limits import Limits
from ferrule._native import Constructor, Definition, Run, Term

__all__ = [
    "Always",
    "Case",
    "Constructor",
    "Definition",
    "DefinitionError",
    "Different",
    "Error",
    "Fact",
    "GaveUp",
    "LimitError",
    "Limits",
    "Match",
    "NotAlways",
    "Place",
    "Proved",
    "Run",
    "Same",
    "Summary",
    "Term",
    "UndefinedError",
    "UnknownError",
    "UnsupportedError",
    "Values",
    "Where",
    "check_rule",
    "equivalent",
]
