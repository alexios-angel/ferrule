"""Turns a few x86-64 instructions, as objdump writes them, into p-code.

It is only here to give the tests p-code of real machine code. Registers and flags have the offsets
that Ghidra gives them.
"""

from collections.abc import Callable, Iterator
from typing import NamedTuple

from lark import Lark, Token, Transformer

Varnode = tuple[str, int, int]
Op = tuple[object, ...]
Data = tuple[object, ...]


class Memory(NamedTuple):
    """An operand in memory: its size, if it says one, and what its address is the sum of."""

    size: int
    # A register with a factor, or a number.
    terms: list[tuple[Varnode, int] | int]


# A number stands for itself.
Operand = Varnode | Memory | int

GRAMMAR = """
start: [operand ("," operand)*]
?operand: NAME -> register
        | NUMBER -> constant
        | [SIZE "PTR"] "[" term (("+" term) | minus)* "]" -> memory
        | HEX "<" /[^>]+/ ">" -> target
?term: NAME ["*" SCALE] -> scaled
     | NUMBER -> plus
minus: "-" NUMBER
SIZE: "BYTE" | "WORD" | "DWORD" | "QWORD"
SCALE: /[1248]/
NAME.2: /[a-z][a-z0-9]*[a-z0-9]/
NUMBER.3: /0x[0-9a-f]+/ | /[0-9]+(?=[,\\]]|$)/
HEX: /[0-9a-f]+/
%ignore " "
"""
SIZES = {"BYTE": 1, "WORD": 2, "DWORD": 4, "QWORD": 8}


def register_table() -> dict[str, Varnode]:
    """Every name of a register."""
    table = {}
    for index, name in enumerate(["ax", "cx", "dx", "bx", "sp", "bp", "si", "di"]):
        low = name[0] + "l" if index < 4 else name + "l"
        for size, text in ((8, "r" + name), (4, "e" + name), (2, name), (1, low)):
            table[text] = ("register", 8 * index, size)
        if index < 4:
            table[name[0] + "h"] = ("register", 8 * index + 1, 1)
    for number in range(8, 16):
        for size, end in ((8, ""), (4, "d"), (2, "w"), (1, "b")):
            table[f"r{number}{end}"] = ("register", 0x80 + 8 * (number - 8), size)
    for number in range(16):
        table[f"xmm{number}"] = ("register", 0x1200 + 0x40 * number, 8)
    return table


REGISTERS = register_table()
RSP, RBP = REGISTERS["rsp"], REGISTERS["rbp"]
CF, ZF, SF, OF = (("register", offset, 1) for offset in (0x200, 0x206, 0x207, 0x20B))
KEPT = [REGISTERS[name] for name in ("rbx", "rbp", "r12", "r13", "r14", "r15")]
PARAMETERS = ["rdi", "rsi", "rdx", "rcx", "r8", "r9"]


def const(value: int, size: int) -> Varnode:
    """A constant."""
    return ("const", value % (1 << 8 * size), size)


def sized(register: Varnode, size: int) -> Varnode:
    """The lowest bytes of a register."""
    return (register[0], register[1], size)


class Operands(Transformer[Token, list[Operand]]):
    """Turns what the parser finds into operands."""

    def start(self, items: list[Operand | None]) -> list[Operand]:
        return [item for item in items if item is not None]

    def register(self, items: list[Token]) -> Varnode:
        return REGISTERS[items[0]]

    def constant(self, items: list[Token]) -> int:
        return int(items[0], 0)

    def target(self, items: list[Token]) -> Varnode:
        return ("ram", int(items[0], 16), 8)

    def scaled(self, items: list[Token | None]) -> tuple[Varnode, int]:
        name, scale = items
        assert name is not None
        return (REGISTERS[name], int(scale or 1))

    def plus(self, items: list[Token]) -> int:
        return int(items[0], 0)

    def minus(self, items: list[Token]) -> int:
        return -int(items[0], 0)

    def memory(self, items: list[Token | tuple[Varnode, int] | int | None]) -> Memory:
        size, *terms = items
        found = [term for term in terms if isinstance(term, (tuple, int))]
        return Memory(SIZES[str(size)] if size else 0, found)


PARSER = Lark(GRAMMAR, parser="lalr", maybe_placeholders=True)


def parse(text: str) -> list[Operand]:
    """The operands of an instruction."""
    return Operands().transform(PARSER.parse(text))


class Lifter:
    """Collects the operations of one instruction."""

    def __init__(self) -> None:
        """Starts with nothing."""
        self.ops: list[Op] = []
        self.used = 0

    def temporary(self, size: int) -> Varnode:
        """A new place."""
        self.used += 16
        return ("unique", self.used, size)

    def make(self, name: str, size: int, *inputs: Varnode | str) -> Varnode:
        """An operation whose result goes to a new place."""
        out = self.temporary(size)
        self.ops.append((name, out, *inputs))
        return out

    def address(self, memory: Memory) -> Varnode:
        """The address of an operand in memory."""
        total: Varnode | None = None
        for term in memory.terms:
            if isinstance(term, int):
                part = const(term, 8)
            else:
                part, scale = term
                part = part if scale == 1 else self.make("INT_MULT", 8, part, const(scale, 8))
            total = part if total is None else self.make("INT_ADD", 8, total, part)
        assert total is not None
        return total

    def read(self, operand: Operand, size: int) -> Varnode:
        """The value of an operand."""
        if isinstance(operand, int):
            return const(operand, size)
        if isinstance(operand, Memory):
            return self.make("LOAD", operand.size or size, "ram", self.address(operand))
        return operand if operand[1] < 0x1000 else sized(operand, size)

    def write(self, operand: Operand, value: Varnode) -> None:
        """Gives an operand a value. One of 4 bytes clears the upper half of its register."""
        assert not isinstance(operand, int)
        if isinstance(operand, Memory):
            self.ops.append(("STORE", "ram", self.address(operand), value))
            return
        self.ops.append(("COPY", sized(operand, value[2]), value))
        if value[2] == 4 and operand[1] < 0x1000:
            self.ops.append(("INT_ZEXT", sized(operand, 8), sized(operand, 4)))

    def signs(self, value: Varnode) -> None:
        """The flags that depend only on the result."""
        zero = const(0, value[2])
        self.ops.append(("INT_SLESS", SF, value, zero))
        self.ops.append(("INT_EQUAL", ZF, value, zero))

    def condition(self, code: str) -> Varnode:
        """One byte that says whether a condition holds."""
        positive = CONDITIONS.get(code)
        if positive is None:
            return self.make("BOOL_NEGATE", 1, CONDITIONS[NEGATED[code]](self))
        return positive(self)


CONDITIONS: dict[str, Callable[[Lifter], Varnode]] = {
    "e": lambda lift: ZF,
    "s": lambda lift: SF,
    "b": lambda lift: CF,
    "o": lambda lift: OF,
    "be": lambda lift: lift.make("BOOL_OR", 1, CF, ZF),
    "l": lambda lift: lift.make("INT_NOTEQUAL", 1, SF, OF),
    "le": lambda lift: lift.make("BOOL_OR", 1, ZF, lift.make("INT_NOTEQUAL", 1, SF, OF)),
}
NEGATED = {"ne": "e", "ns": "s", "ae": "b", "no": "o", "a": "be", "ge": "l", "g": "le"}


def size_of(operands: list[Operand]) -> int:
    """The size of an instruction's operands."""
    sizes = [item[2] for item in operands if not isinstance(item, (Memory, int))]
    sizes += [item.size for item in operands if isinstance(item, Memory) and item.size]
    return sizes[0]


def arithmetic(lift: Lifter, name: str, operands: list[Operand]) -> None:
    """`add`, `sub`, `cmp`, `and`, `or`, `xor`, `test`, with their flags."""
    size = size_of(operands)
    a, b = (lift.read(operand, size) for operand in operands)
    if name in {"add", "sub", "cmp"}:
        carry, overflow, op = {
            "add": ("INT_CARRY", "INT_SCARRY", "INT_ADD"),
        }.get(name, ("INT_LESS", "INT_SBORROW", "INT_SUB"))
        lift.ops += [(carry, CF, a, b), (overflow, OF, a, b)]
    else:
        op = {"test": "INT_AND"}.get(name, f"INT_{name.upper()}")
        lift.ops += [("COPY", CF, const(0, 1)), ("COPY", OF, const(0, 1))]
    value = lift.make(op, size, a, b)
    if name not in {"cmp", "test"}:
        lift.write(operands[0], value)
    lift.signs(value)


def shift(lift: Lifter, name: str, operands: list[Operand]) -> None:
    """`shl`, `shr` and `sar`. Of the flags, only those that gcc reads are set."""
    size = size_of(operands[:1])
    a = lift.read(operands[0], size)
    count = operands[1] if len(operands) > 1 else 1
    by = lift.make("INT_AND", 1, lift.read(count, 1), const(63 if size == 8 else 31, 1))
    op = {"shl": "INT_LEFT", "shr": "INT_RIGHT", "sar": "INT_SRIGHT"}[name]
    value = lift.make(op, size, a, by)
    lift.write(operands[0], value)
    # With a constant count, the result decides these. Otherwise nobody reads them.
    if isinstance(count, int):
        lift.signs(value)


def rotate(lift: Lifter, name: str, operands: list[Operand]) -> None:
    """`rol` and `ror`. gcc doesn't read their flags."""
    size = size_of(operands[:1])
    a = lift.read(operands[0], size)
    count = operands[1] if len(operands) > 1 else 1
    by = lift.make("INT_AND", 1, lift.read(count, 1), const(63 if size == 8 else 31, 1))
    rest = lift.make("INT_SUB", 1, const(8 * size, 1), by)
    left, right = (by, rest) if name == "rol" else (rest, by)
    high, low = lift.make("INT_LEFT", size, a, left), lift.make("INT_RIGHT", size, a, right)
    lift.write(operands[0], lift.make("INT_OR", size, high, low))


def multiply(lift: Lifter, _: str, operands: list[Operand]) -> None:
    """`imul` with two or three operands."""
    size = size_of(operands)
    a, b = (lift.read(operand, size) for operand in operands[-2:])
    lift.write(operands[0], lift.make("INT_MULT", size, a, b))


def multiply_wide(lift: Lifter, name: str, operands: list[Operand]) -> None:
    """`mul` and `imul` with one operand, whose result has two registers."""
    size, extend = size_of(operands), "INT_ZEXT" if name == "mul" else "INT_SEXT"
    low, high = sized(REGISTERS["rax"], size), sized(REGISTERS["rdx"], size)
    a = lift.make(extend, 2 * size, low)
    b = lift.make(extend, 2 * size, lift.read(operands[0], size))
    product = lift.make("INT_MULT", 2 * size, a, b)
    lift.write(low, lift.make("SUBPIECE", size, product, const(0, 4)))
    lift.write(high, lift.make("SUBPIECE", size, product, const(size, 4)))


def divide(lift: Lifter, name: str, operands: list[Operand]) -> None:
    """`div` and `idiv`: two registers divided by one. A quotient that doesn't fit is left out."""
    size = size_of(operands)
    low, high = sized(REGISTERS["rax"], size), sized(REGISTERS["rdx"], size)
    extend, over, rest = (
        ("INT_ZEXT", "INT_DIV", "INT_REM")
        if name == "div"
        else ("INT_SEXT", "INT_SDIV", "INT_SREM")
    )
    whole = lift.make("PIECE", 2 * size, high, low)
    by = lift.make(extend, 2 * size, lift.read(operands[0], size))
    quotient = lift.make(over, 2 * size, whole, by)
    remainder = lift.make(rest, 2 * size, whole, by)
    lift.write(low, lift.make("SUBPIECE", size, quotient, const(0, 4)))
    lift.write(high, lift.make("SUBPIECE", size, remainder, const(0, 4)))


def move(lift: Lifter, name: str, operands: list[Operand]) -> None:
    """`mov` and its relatives."""
    size = size_of(operands)
    if name == "lea":
        assert isinstance(operands[1], Memory)
        lift.write(operands[0], sized(lift.address(operands[1]), size))
    elif name in {"movzx", "movsx", "movsxd"}:
        value = lift.read(operands[1], size_of(operands[1:]))
        extend = "INT_ZEXT" if name == "movzx" else "INT_SEXT"
        lift.write(operands[0], lift.make(extend, size, value))
    else:
        lift.write(operands[0], lift.read(operands[1], size))


def reverse(lift: Lifter, _: str, operands: list[Operand]) -> None:
    """`bswap`, which turns the order of the bytes round."""
    size = size_of(operands)
    value = lift.read(operands[0], size)
    bytes_ = [lift.make("SUBPIECE", 1, value, const(index, 4)) for index in range(size)]
    whole = bytes_[0]
    for byte in bytes_[1:]:
        whole = lift.make("PIECE", whole[2] + 1, whole, byte)
    lift.write(operands[0], whole)


def unary(lift: Lifter, name: str, operands: list[Operand]) -> None:
    """`neg` and `not`."""
    size = size_of(operands)
    a = lift.read(operands[0], size)
    if name == "neg":
        lift.ops.append(("INT_NOTEQUAL", CF, a, const(0, size)))
        lift.ops.append(("INT_SBORROW", OF, const(0, size), a))
    value = lift.make("INT_2COMP" if name == "neg" else "INT_NEGATE", size, a)
    lift.write(operands[0], value)
    if name == "neg":
        lift.signs(value)


def widen(lift: Lifter, name: str, _: list[Operand]) -> None:
    """`cdqe`, `cdq` and `cqo`."""
    rax, rdx = REGISTERS["rax"], REGISTERS["rdx"]
    if name == "cdqe":
        lift.ops.append(("INT_SEXT", rax, sized(rax, 4)))
        return
    size = 4 if name == "cdq" else 8
    lift.write(sized(rdx, size), lift.make("INT_SRIGHT", size, sized(rax, size), const(63, 1)))


def stack(lift: Lifter, name: str, operands: list[Operand]) -> None:
    """`push`, `pop`, `leave`, `call` and `ret`."""
    if name in {"push", "call"}:
        lift.ops.append(("INT_SUB", RSP, RSP, const(8, 8)))
    if name == "push":
        assert operands[0] != RSP
        lift.ops.append(("STORE", "ram", RSP, lift.read(operands[0], 8)))
        return
    if name == "leave":
        lift.ops.append(("COPY", RSP, RBP))
        operands = [RBP]
    value = lift.make("LOAD", 8, "ram", RSP)
    lift.ops.append(("INT_ADD", RSP, RSP, const(8, 8)))
    lift.ops.append(("RETURN", value) if name == "ret" else ("COPY", operands[0], value))


def floats(lift: Lifter, name: str, operands: list[Operand]) -> None:
    """Scalar floating-point instructions, whose operands are registers."""
    size = 4 if name.endswith("ss") else 8
    out = operands[0]
    assert not isinstance(out, (Memory, int))
    a, b = sized(out, size), lift.read(operands[1], size)
    if name == "cvttsd2si":
        value = lift.make("FLOAT_TRUNC", out[2], lift.read(operands[1], 8))
        lift.write(out, value)
    elif name == "cvtsi2sd":
        lift.ops.append(("INT2FLOAT", a, operands[1]))
    else:
        op = {"add": "ADD", "sub": "SUB", "mul": "MULT", "div": "DIV"}[name[:3]]
        lift.ops.append((f"FLOAT_{op}", a, a, b))


def larger(lift: Lifter, _: str, operands: list[Operand]) -> None:
    """`maxsd`, which gives the second one unless the first one is larger."""
    out = operands[0]
    assert not isinstance(out, (Memory, int))
    a, b = sized(out, 8), lift.read(operands[1], 8)
    condition = lift.make("FLOAT_LESS", 1, b, a)
    lift.ops += [("CBRANCH", const(2, 4), condition), ("COPY", a, b)]


def nothing(lift: Lifter, name: str, operands: list[Operand]) -> None:
    """Padding."""


INSTRUCTIONS: dict[str, Callable[[Lifter, str, list[Operand]], None]] = {
    **dict.fromkeys(["add", "sub", "cmp", "and", "or", "xor", "test"], arithmetic),
    **dict.fromkeys(["shl", "shr", "sar"], shift),
    **dict.fromkeys(["rol", "ror"], rotate),
    **dict.fromkeys(["mov", "movabs", "lea", "movzx", "movsx", "movsxd", "movapd"], move),
    **dict.fromkeys(["mul", "imul"], multiply_wide),
    **dict.fromkeys(["div", "idiv"], divide),
    **dict.fromkeys(["neg", "not"], unary),
    "bswap": reverse,
    **dict.fromkeys(["cdqe", "cdq", "cqo"], widen),
    **dict.fromkeys(["push", "pop", "leave", "ret"], stack),
    **dict.fromkeys(
        [f"{op}s{size}" for op in ("add", "sub", "mul", "div") for size in "sd"], floats
    ),
    **dict.fromkeys(["cvttsd2si", "cvtsi2sd"], floats),
    "maxsd": larger,
    **dict.fromkeys(["nop", "xchg", "data16", "cs"], nothing),
}


def lift(address: int, text: str, after: int) -> list[Op]:
    """The operations of the instruction at an address, whose next one is at `after`."""
    name, _, rest = text.partition(" ")
    operands: list[Operand] = [] if name in {"nop", "data16", "cs"} else parse(rest.strip())
    lifter = Lifter()
    if name == "jmp":
        lifter.ops.append(("BRANCH", operands[0]))
    elif name == "call":
        lifter.ops.append(("INT_SUB", RSP, RSP, const(8, 8)))
        lifter.ops.append(("STORE", "ram", RSP, const(after, 8)))
        lifter.ops.append(("CALL", operands[0]))
    elif name.startswith("j"):
        lifter.ops.append(("CBRANCH", operands[0], lifter.condition(name[1:])))
    elif name.startswith("set"):
        lifter.write(operands[0], lifter.condition(name[3:]))
    elif name.startswith("cmov"):
        conditional_move(lifter, name[4:], operands)
    elif name == "imul" and len(operands) > 1:
        multiply(lifter, name, operands)
    elif name == "pxor" and operands[0] == operands[1]:
        lifter.ops.append(("COPY", operands[0], const(0, 8)))
    else:
        INSTRUCTIONS[name](lifter, name, operands)
    return lifter.ops


def conditional_move(lift: Lifter, code: str, operands: list[Operand]) -> None:
    """`cmov`, as a branch over the rest of the instruction, which is how Ghidra writes it."""
    size = size_of(operands)
    value = lift.read(operands[1], size)
    # Even if nothing is moved, the upper half is cleared.
    lift.write(operands[0], lift.read(operands[0], size))
    condition = lift.make("BOOL_NEGATE", 1, lift.condition(code))
    at = len(lift.ops)
    lift.write(operands[0], value)
    lift.ops.insert(at, ("CBRANCH", const(len(lift.ops) - at + 1, 4), condition))


def instructions(text: str) -> Iterator[tuple[int, str]]:
    """The addresses and the texts of the instructions that objdump prints for a function."""
    for line in text.splitlines()[1:]:
        address, _, rest = line.partition(":")
        yield int(address, 16), rest.partition("#")[0].strip()


def place(kind_size: int, index: int, is_float: bool) -> Varnode:
    """Where a parameter arrives."""
    if is_float:
        return ("register", 0x1200 + 0x40 * index, kind_size)
    return sized(REGISTERS[PARAMETERS[index]], kind_size)


def interface(parameters: list[tuple[int, bool]], result: tuple[int, bool] | None) -> Data:
    """The calling convention of Linux, for parameters with these sizes that are floats or not."""
    counts, places = [0, 0], []
    for size, is_float in parameters:
        places.append(place(size, counts[is_float], is_float))
        counts[is_float] += 1
    gives: Data = ("nothing",)
    if result is not None:
        size, is_float = result
        gives = ("register", 0x1200 if is_float else 0, size)
    return ("interface", places, gives, RSP, ("stack", 0, 8), 8, KEPT)


def function(text: str, own: Data, callees: dict[int, Data]) -> Data:
    """The p-code of a function that objdump has printed."""
    lines = list(instructions(text))
    ends = [address for address, _ in lines[1:]] + [lines[-1][0] + 1]
    code = {
        address: ("instruction", lift(address, line, end), end)
        for (address, line), end in zip(lines, ends, strict=True)
    }
    return ("function", lines[0][0], code, own, callees)
