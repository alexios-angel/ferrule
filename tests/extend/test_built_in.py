"""What tasks.toml asks of the operation that rotates."""

import pytest

from ferrule import Definition, UndefinedError

ROTATE = """
module ROTATE
  imports BITS
  syntax Bits ::= rotateLeft(Bits, Int) [function, hook(BITS.rotateLeft), symbol(rotateLeft)]
endmodule
"""


@pytest.fixture(scope="module")
def definition() -> Definition:
    return Definition.from_k_text(ROTATE, "rotate.k")


@pytest.mark.parametrize(
    ("bits", "distance", "wanted"),
    [
        ("10010110", 0, "10010110"),
        ("10010110", 1, "00101101"),
        ("10010110", 7, "01001011"),
        ("10010110", 8, "10010110"),
        ("10010110", 9, "00101101"),
        ("10010110", 2**70 + 1, "00101101"),
        ("1", 5, "1"),
        ("1" + 63 * "0", 1, 63 * "0" + "1"),
        ("11" + 254 * "0", 1, "1" + 254 * "0" + "1"),
    ],
)
def test_bits_go_around(definition: Definition, bits: str, distance: int, wanted: str) -> None:
    value = ("bits", int(bits, 2), len(bits))
    rotated = definition.evaluate(("rotateLeft", value, distance))
    assert str(rotated) == f"{int(wanted, 2)}p{len(bits)}"


def test_a_negative_distance_has_no_result(definition: Definition) -> None:
    with pytest.raises(UndefinedError):
        definition.evaluate(("rotateLeft", ("bits", 1, 8), -1))
