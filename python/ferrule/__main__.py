"""The `ferrule` command."""

import os
import signal
import sys

from ferrule._native import run_command
from ferrule._solver import z3


def main() -> int:
    """Run the command with the arguments of this process, and give its exit code."""
    # The work is done in Rust, which would not notice that Python has caught Ctrl-C.
    signal.signal(signal.SIGINT, signal.SIG_DFL)
    # The Z3 that was installed with Ferrule need not be on the path.
    os.environ["FERRULE_Z3"] = z3()
    return run_command()


if __name__ == "__main__":
    sys.exit(main())
