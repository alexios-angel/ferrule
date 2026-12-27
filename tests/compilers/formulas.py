"""A formula in C for every p-code operation, written from the text of its reference.

`a` and `b` are the operands, `sa` and `sb` the same bits with a sign, `A` and `B` the bits as
64-bit numbers, and `{w}` is the width. Without what is in `CHECK`, there is no result.
"""

from itertools import product
from typing import NamedTuple

from cases import float_bits, values


class Formula(NamedTuple):
    """An operation: how to compute it, how many operands it has, and what sizes they can have."""

    text: str
    operands: int = 2
    # The size of the result in bytes, or 0 if it is that of the operands.
    out: int = 0
    widths: tuple[int, ...] = (8, 16, 32, 64)
    is_float: bool = False


FLOAT = (32, 64)


def of_floats(text: str, operands: int = 2, out: int = 0) -> Formula:
    """A formula with `f` for the function from bits to a float, and `b` for the way back."""
    text = text.replace("F(", "f{w}(").replace("BITS(", "b{w}(")
    return Formula(text, operands, out, FLOAT, is_float=True)


FORMULAS = {
    "INT_ADD": Formula("a + b"),
    "INT_SUB": Formula("a - b"),
    "INT_MULT": Formula("(uint64_t) a * b"),
    "INT_DIV": Formula("CHECK(b) a / b"),
    "INT_REM": Formula("CHECK(b) a % b"),
    "INT_SDIV": Formula("CHECK(b && !(sb == -1 && sa == (S) (1ull << ({w} - 1)))) sa / sb"),
    "INT_SREM": Formula("CHECK(b && !(sb == -1 && sa == (S) (1ull << ({w} - 1)))) sa % sb"),
    "INT_AND": Formula("a & b"),
    "INT_OR": Formula("a | b"),
    "INT_XOR": Formula("a ^ b"),
    "INT_LEFT": Formula("B < {w} ? (uint64_t) a << B : 0"),
    "INT_RIGHT": Formula("B < {w} ? a >> B : 0"),
    "INT_SRIGHT": Formula("sa >> (B < {w} ? B : {w} - 1)"),
    "INT_EQUAL": Formula("a == b", out=1),
    "INT_NOTEQUAL": Formula("a != b", out=1),
    "INT_LESS": Formula("a < b", out=1),
    "INT_LESSEQUAL": Formula("a <= b", out=1),
    "INT_SLESS": Formula("sa < sb", out=1),
    "INT_SLESSEQUAL": Formula("sa <= sb", out=1),
    "INT_CARRY": Formula("(U) ((wide) a + b >> {w})", out=1),
    "INT_SCARRY": Formula("(S) ((swide) sa + sb) != (swide) sa + sb", out=1),
    "INT_SBORROW": Formula("(S) ((swide) sa - sb) != (swide) sa - sb", out=1),
    "INT_2COMP": Formula("-A", 1),
    "INT_NEGATE": Formula("~A", 1),
    "COPY": Formula("a", 1),
    "CAST": Formula("a", 1),
    "INT_ZEXT": Formula("a", 1, 8, (8, 16, 32)),
    "INT_SEXT": Formula("(int64_t) sa", 1, 8, (8, 16, 32)),
    "POPCOUNT": Formula("__builtin_popcountll(A)", 1),
    "LZCOUNT": Formula("A ? __builtin_clzll(A) - (64 - {w}) : {w}", 1),
    "BOOL_NEGATE": Formula("!a", 1, 1, (8,)),
    "BOOL_AND": Formula("a && b", out=1, widths=(8,)),
    "BOOL_OR": Formula("a || b", out=1, widths=(8,)),
    "BOOL_XOR": Formula("!a != !b", out=1, widths=(8,)),
    "PIECE": Formula("(uint64_t) a << {w} | b", out=-2, widths=(8, 16, 32)),
    "PTRSUB": Formula("a + b", widths=FLOAT),
    "FLOAT_ADD": of_floats("BITS(F(A) + F(B))"),
    "FLOAT_SUB": of_floats("BITS(F(A) - F(B))"),
    "FLOAT_MULT": of_floats("BITS(F(A) * F(B))"),
    "FLOAT_DIV": of_floats("BITS(F(A) / F(B))"),
    "FLOAT_EQUAL": of_floats("F(A) == F(B)", out=1),
    "FLOAT_NOTEQUAL": of_floats("F(A) != F(B)", out=1),
    "FLOAT_LESS": of_floats("F(A) < F(B)", out=1),
    "FLOAT_LESSEQUAL": of_floats("F(A) <= F(B)", out=1),
    "FLOAT_NAN": of_floats("isnan(F(A))", 1, 1),
    "FLOAT_NEG": of_floats("BITS(-F(A))", 1),
    "FLOAT_ABS": of_floats("BITS(fabs(F(A)))", 1),
    "FLOAT_SQRT": Formula("b{w}(({w} == 32) ? sqrtf(f{w}(A)) : sqrt(f{w}(A)))", 1, 0, FLOAT, True),
    "FLOAT_CEIL": of_floats("BITS(ceil(F(A)))", 1),
    "FLOAT_FLOOR": of_floats("BITS(floor(F(A)))", 1),
    "FLOAT_ROUND": of_floats("BITS(rint(F(A)))", 1),
    "INT2FLOAT": Formula("b64((double) sa)", 1, 8),
    "FLOAT2FLOAT": Formula("{w} == 32 ? b64(f32(A)) : b32(f64(A))", 1, -3, FLOAT, True),
    "FLOAT_TRUNC": Formula("(int64_t) f{w}(A)", 1, 8, FLOAT, True),
}


class FormulaCase(NamedTuple):
    """An operation for one width."""

    name: str
    width: int

    @property
    def title(self) -> str:
        """How a line of the results starts."""
        return f"{self.name} {self.width}"

    @property
    def out(self) -> int:
        """The size of the result in bytes."""
        out = FORMULAS[self.name].out
        # Twice as wide, or the other size of a float.
        return {0: self.width // 8, -2: self.width // 4, -3: 96 // 8 - self.width // 8}.get(
            out, out
        )

    def inputs(self) -> list[tuple[int, int]]:
        """The bits of the operands. The second ones are 0 if there is only one."""
        formula = FORMULAS[self.name]
        if self.name.startswith("BOOL"):
            items = [0, 1]
        elif formula.is_float:
            numbers = [2.5, -3.5, 0.49999997, 1e30, 1e-40]
            items = values(f"float{self.width}")
            items += [float_bits(number, self.width) for number in numbers]
            if self.name == "FLOAT_TRUNC":
                items = [float_bits(x, self.width) for x in (0.0, -0.0, 1.5, -2.5, 3e9, -9e18)]
        else:
            items = values(f"int{self.width}")
        return list(product(items, items if formula.operands == 2 else [0]))


def formula_cases() -> list[FormulaCase]:
    """Every operation for every width that it can have."""
    return [FormulaCase(name, width) for name, f in FORMULAS.items() for width in f.widths]
