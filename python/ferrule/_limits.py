"""What a question may use."""

from dataclasses import dataclass


@dataclass(frozen=True, kw_only=True)
class Limits:
    """What a question may use. When it needs more, it raises `LimitError`.

    `steps` counts the rules that are applied, those of functions included. `memory` is in bytes.
    """

    steps: int | None = None
    seconds: float | None = None
    memory: int = 1 << 30
