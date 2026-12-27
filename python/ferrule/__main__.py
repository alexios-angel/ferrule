"""The `ferrule` command."""

import signal
import sys

from ferrule._native import run_command


def main() -> int:
    """Run the command with the arguments of this process, and give its exit code."""
    # The work is done in Rust, which would not notice that Python has caught Ctrl-C.
    signal.signal(signal.SIGINT, signal.SIG_DFL)
    return run_command()


if __name__ == "__main__":
    sys.exit(main())
