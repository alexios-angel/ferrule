"""The exceptions that Ferrule raises by itself."""


class Error(Exception):
    """The base of them all."""


class DefinitionError(Error, SyntaxError):
    """A definition or a term that can't be read.

    It is a kind of `SyntaxError`, so Python shows the file, the line and a marker.
    """


class LimitError(Error):
    """A question needs more steps, time or memory than its limits allow."""


class UndefinedError(Error):
    """A function has no value for these arguments."""


class UnknownError(Error):
    """What happens next depends on something that isn't known."""


class UnsupportedError(Error):
    """The definition uses an operation that Ferrule doesn't have."""
