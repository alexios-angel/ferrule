"""Random programs in C on a machine whose `int` has 4 bits and whose `char` has 3.

There are so few inputs that all of them can be tried. What the programs do is worked out here in
Python, by another way than Ferrule's, so a mistake in Ferrule can't hide itself.
"""

import random
from collections.abc import Callable, Iterator
from functools import cache
from itertools import product
from pathlib import Path
from typing import Any, NamedTuple

from ferrule import Definition

FOLDER = Path(__file__).parents[2] / "definitions"
INT = 4
WIDTHS = {"int32": INT, "uint32": INT, "int8": 3, "uint8": 3}
# How the tree is told about that machine.
SMALLER = [
    ("rule bitsOf(int32)   => 32", f"rule bitsOf(int32)   => {INT}"),
    ("rule bitsOf(uint32)  => 32", f"rule bitsOf(uint32)  => {INT}"),
    ("rule bitsOf(int8)    => 8", "rule bitsOf(int8)    => 3"),
    ("rule bitsOf(uint8)   => 8", "rule bitsOf(uint8)   => 3"),
    (
        "0 -Int 2 ^Int 31 <Int I andBool I <Int 2 ^Int 31",
        "0 -Int 2 ^Int 3 <Int I andBool I <Int 2 ^Int 3",
    ),
    (
        "isInteger(T) andThenBool bitsOf(T) <Int 32",
        f"isInteger(T) andThenBool bitsOf(T) <Int {INT}",
    ),
    # What a hole gives comes from bytes.
    (
        "load(R, bits(Place, addressWidth), Width, false)",
        "slice(load(R, bits(Place, addressWidth), 8, false), 0, Width)",
    ),
]

type Code = tuple[Any, ...]
type Random = random.Random
# Everything that a caller can see: the calls with their arguments, and the result, or why there is
# none.
type Effect = tuple[tuple[int, ...], int | str] | None

ARITHMETIC = ["+", "-", "*", "/", "%", "&", "|", "^"]
SHIFTS = ["<<", ">>"]
COMPARISONS = ["<", "<=", ">", ">=", "==", "!="]
LOGIC = ["&&", "||"]
GROUPS = [ARITHMETIC, SHIFTS, COMPARISONS, LOGIC]


@cache
def small_tree() -> Definition:
    """The tree for C, with these small numbers."""
    files = {file.name: file.read_text() for file in FOLDER.glob("*.k")}
    for old, new in SMALLER:
        (name,) = [name for name, text in files.items() if old in text]
        assert files[name].count(old) == 1, old
        files[name] = files[name].replace(old, new)
    return Definition.from_k_text(files.pop("tree.k"), "tree.k", files=files)


class Undefined(Exception):
    """The program does something that C doesn't define."""


class Returned(Exception):
    """Carries the result out of a statement, or why there won't be any."""


def wrap(kind: str, value: int) -> int:
    """The number of a type that has the same low bits."""
    width = WIDTHS[kind]
    value %= 1 << width
    return value - (1 << width) if kind[0] == "i" and value >> (width - 1) else value


# More than any of the programs without a loop asks for. The others are stopped there.
CALLS = 16
# What the calls give. The first call gives every number.
ANSWERS = [
    tuple(wrap("int32", first + index * step) for index in range(CALLS))
    for step in (0, 1, 5)
    for first in range(1 << INT)
]


def quotient(a: int, b: int) -> int:
    """A division that rounds to zero."""
    if b == 0:
        raise Undefined
    return abs(a) // abs(b) * (1 if (a < 0) == (b < 0) else -1)


COMPUTE: dict[str, Callable[[int, int], int]] = {
    "+": lambda a, b: a + b,
    "-": lambda a, b: a - b,
    "*": lambda a, b: a * b,
    "/": quotient,
    "%": lambda a, b: a - quotient(a, b) * b,
    "&": lambda a, b: a & b,
    "|": lambda a, b: a | b,
    "^": lambda a, b: a ^ b,
    "<": lambda a, b: a < b,
    "<=": lambda a, b: a <= b,
    ">": lambda a, b: a > b,
    ">=": lambda a, b: a >= b,
    "==": lambda a, b: a == b,
    "!=": lambda a, b: a != b,
}


def operate(op: str, left: tuple[str, int], right: tuple[str, int]) -> tuple[str, int]:
    """What an operator gives for two numbers that are at least as wide as an `int`."""
    (kind, a), (other, b) = left, right
    if op in SHIFTS:
        if not 0 <= b < INT:
            raise Undefined
        if op == ">>":
            return kind, a >> b
        if kind == "int32" and (a < 0 or a << b >= 1 << (INT - 1)):
            raise Undefined
        return kind, wrap(kind, a << b)
    if "uint32" in (kind, other):
        kind, a, b = "uint32", wrap("uint32", a), wrap("uint32", b)
    if op == "%" and kind == "int32" and b == -1 and a == -(1 << (INT - 1)):
        raise Undefined
    result = int(COMPUTE[op](a, b))
    if op in COMPARISONS:
        return "int32", result
    if kind == "int32" and wrap(kind, result) != result:
        raise Undefined
    return kind, wrap(kind, result)


class Run:
    """One run of a program."""

    def __init__(self, values: dict[str, tuple[str, int]], answers: tuple[int, ...]) -> None:
        """`answers` has what each call gives."""
        self.values = values
        self.answers = answers
        self.calls: list[int] = []
        self.seen: set[tuple[Any, ...]] = set()

    def value(self, code: Code) -> tuple[str, int]:
        """The type and the value of an expression."""
        match code:
            case ("number", int(number)):
                return "int32", number
            case ("name", str(name)):
                kind, number = self.values[name]
                return "uint32" if kind == "uint32" else "int32", number
            case ("cast", str(kind), inner):
                number = wrap(kind, self.value(inner)[1])
                return "uint32" if kind == "uint32" else "int32", number
            case ("!", inner):
                return "int32", int(self.value(inner)[1] == 0)
            case ("~", inner):
                kind, number = self.value(inner)
                return kind, wrap(kind, ~number)
            case ("neg", inner):
                given = self.value(inner)
                return operate("-", (given[0], 0), given)
            case ("&&" | "||" as op, a, b):
                first = self.value(a)[1] != 0
                is_settled = first == (op == "||")
                return "int32", int(first if is_settled else self.value(b)[1] != 0)
            case ("?", test, a, b):
                kind, number = self.value(a if self.value(test)[1] else b)
                kind = "uint32" if "uint32" in (self.kind(a), self.kind(b)) else kind
                return kind, wrap(kind, number)
            case (str(op), a, b):
                return operate(op, self.value(a), self.value(b))
        raise AssertionError(code)

    def kind(self, code: Code) -> str:
        """The type of an expression, which doesn't depend on its value."""
        match code:
            case ("number", _) | ("!", _):
                return "int32"
            case ("name", name):
                return "uint32" if self.values[name][0] == "uint32" else "int32"
            case ("cast", kind, _):
                return "uint32" if kind == "uint32" else "int32"
            case ("~" | "neg", inner):
                return self.kind(inner)
            case (op, a, _) if op in SHIFTS:
                return self.kind(a)
            case (op, _, _) if op in COMPARISONS + LOGIC:
                return "int32"
            case (_, *_, a, b):
                return "uint32" if "uint32" in (self.kind(a), self.kind(b)) else "int32"
        raise AssertionError(code)

    def call(self, code: Code) -> int:
        """Calls a function that nobody knows."""
        argument = wrap("int32", self.value(code)[1])
        if len(self.calls) == len(self.answers):
            raise Returned("stopped")
        self.calls.append(argument)
        return self.answers[len(self.calls) - 1]

    def do(self, code: Code) -> None:
        """Runs a statement."""
        match code:
            case ("set", name, value):
                self.set(name, self.value(value)[1])
            case ("ask", name, value):
                self.set(name, self.call(value))
            case ("if", test, *sides):
                index = 0 if self.value(test)[1] else 1
                self.do(sides[index])
            case ("while" | "do", *_):
                self.loop(code)
            case ("return", value):
                raise Returned(wrap("int32", self.value(value)[1]))
            case ("all", *parts):
                for part in parts:
                    self.do(part)

    def loop(self, code: Code) -> None:
        """Runs a loop."""
        kind, place, *rest = code
        test, body = rest if kind == "while" else reversed(rest)
        while self.enter(place) and (kind == "do" or self.value(test)[1]):
            self.do(body)
            if kind == "do" and not self.value(test)[1]:
                break

    def enter(self, place: int) -> bool:
        """Starts a round. If everything is as it was before, the loop goes on for ever."""
        now = place, len(self.calls), *self.values.values()
        if now in self.seen:
            raise Returned("endless")
        self.seen.add(now)
        return True

    def set(self, name: str, value: int) -> None:
        """Gives a variable a value."""
        kind = self.values[name][0]
        self.values[name] = kind, wrap(kind, value)


class Input(NamedTuple):
    """The two parameters, and what each call gives."""

    a: int
    b: int
    answers: tuple[int, ...]


def text_of(code: Code) -> str:
    """An expression or a statement in C."""
    match code:
        case ("number" | "name", value):
            return str(value)
        case ("cast", kind, inner):
            return f"(({kind}) {text_of(inner)})"
        case ("neg" | "!" | "~" as op, inner):
            return f"({op.replace('neg', '-')} {text_of(inner)})"
        case ("?", test, a, b):
            return f"({text_of(test)} ? {text_of(a)} : {text_of(b)})"
        case ("set" | "ask" as kind, name, value):
            call = "ask" if kind == "ask" else ""
            return f"{name} = {call}({text_of(value)});"
        case ("if", test, a, b):
            return f"if ({text_of(test)}) {{ {text_of(a)} }} else {{ {text_of(b)} }}"
        case ("return", value):
            return f"return {text_of(value)};"
        case ("all", *parts):
            return " ".join(map(text_of, parts))
        case (op, a, b):
            return f"({text_of(a)} {op} {text_of(b)})"
    return loop_text(code)


def loop_text(code: Code) -> str:
    """A loop in C."""
    kind, place, first, second = code
    if kind == "while":
        return f"@ {place} while ({text_of(first)}) {{ {text_of(second)} }}"
    return f"@ {place} do {{ {text_of(first)} }} while ({text_of(second)});"


class Program(NamedTuple):
    """A function of an `int32 a` and a `uint8 b`."""

    x: str
    body: Code

    def text(self) -> str:
        """The program in C."""
        return (
            "extern 4096 int32 ask(int32);\n"
            f"int32 f(int32 a, uint8 b) {{ {self.x} x = 1; {text_of(self.body)} }}"
        )

    def effect(self, given: Input) -> Effect:
        """What the caller sees, or `None` if that isn't defined."""
        run = Run(
            {"a": ("int32", given.a), "b": ("uint8", given.b), "x": (self.x, 1)}, given.answers
        )
        try:
            run.do(self.body)
        except Returned as result:
            return tuple(run.calls), result.args[0]
        except Undefined:
            return None
        raise AssertionError("every program ends with a return")

    def effects(self) -> dict[Input, Effect]:
        """What it does for every input. With several calls, not every combination is tried."""
        numbers = range(-(1 << (INT - 1)), 1 << (INT - 1))
        answers = ANSWERS if "ask(" in text_of(self.body) else ANSWERS[:1]
        return {
            given: self.effect(given)
            for given in map(Input._make, product(numbers, range(8), answers))
        }


def is_same(original: Program, proposed: Program) -> bool:
    """Whether a program can take the place of another one, by what was tried."""
    effects = original.effects().items()
    return all(effect is None or proposed.effect(given) == effect for given, effect in effects)


class Expression(NamedTuple):
    """One side of a rewrite rule, where the names are holes."""

    x: str
    code: Code

    def text(self) -> str:
        """The expression, with the type of each hole."""
        holes = {"a": "A:int32", "b": "B:uint8", "x": f"X:{self.x}"}
        code = self.code
        for path, part in list(places(code)):
            if part[0] == "name":
                code = put(code, path, ("name", holes[part[1]]))
        return text_of(code)

    def results(self) -> list[tuple[str, int] | None]:
        """The type and the value for all values of the holes, or `None` if that isn't defined."""
        found: list[tuple[str, int] | None] = []
        for a, b, x in product(range(1 << INT), range(8), range(1 << WIDTHS[self.x])):
            values = {"a": ("int32", a), "b": ("uint8", b), "x": (self.x, x)}
            run = Run({name: (kind, wrap(kind, n)) for name, (kind, n) in values.items()}, ())
            try:
                found.append(run.value(self.code))
            except Undefined:
                found.append(None)
        return found


def rule(rng: Random) -> tuple[Expression, Expression]:
    """An expression and what a rewrite rule could make of it."""
    x = rng.choice(list(WIDTHS))
    before = expression(rng, 2)
    after = before
    for _ in range(rng.choice([1, 1, 2])):
        path, code = rng.choice(list(places(after)))
        after = put(after, path, rewritten(rng, code))
    return Expression(x, before), Expression(x, after)


def expression(rng: Random, depth: int) -> Code:
    """A random expression."""
    if depth == 0 or rng.random() < 0.15:
        if rng.random() < 0.3:
            return "number", rng.randrange(8)
        return "name", rng.choice("abx")
    inner = [expression(rng, depth - 1) for _ in range(3)]
    kind = rng.random()
    if kind < 0.1:
        return "?", *inner
    if kind < 0.25:
        op = rng.choice(["!", "~", "neg", "cast"])
        return ("cast", rng.choice(list(WIDTHS)), inner[0]) if op == "cast" else (op, inner[0])
    group = rng.choices(GROUPS, [6, 2, 2, 1])[0]
    return rng.choice(group), inner[0], inner[1]


def statement(rng: Random, depth: int) -> Code:
    """A random statement."""
    kind = rng.random()
    if depth and kind < 0.4:
        return "if", expression(rng, 2), statement(rng, depth - 1), statement(rng, depth - 1)
    if kind < 0.55:
        return "ask", rng.choice("abx"), expression(rng, 1)
    if kind < 0.65:
        return "return", expression(rng, 2)
    return "set", rng.choice("abx"), expression(rng, 2)


def program(rng: Random) -> Program:
    """A random program."""
    body = [statement(rng, 2) for _ in range(rng.randrange(3))]
    return Program(rng.choice(list(WIDTHS)), ("all", *body, ("return", expression(rng, 3))))


def looping(rng: Random) -> Program:
    """A random program with one loop or two."""
    kind = rng.random()
    second = loop(rng, 2, ("all",)) if kind < 0.3 else ("all",)
    first = loop(rng, 1, second if kind < 0.15 else ("all",))
    body = [first] if kind < 0.15 else [first, second]
    if rng.random() < 0.3:
        body.insert(0, statement(rng, 1))
    return Program(rng.choice(list(WIDTHS)), ("all", *body, ("return", expression(rng, 1))))


def loop(rng: Random, place: int, inner: Code) -> Code:
    """A loop that counts most of the time, with another one in it."""
    name, other = rng.sample("abx", 2)
    step = ("set", name, (rng.choice("+-"), ("name", name), ("number", rng.randrange(1, 4))))
    body = "all", statement(rng, 1), inner, rng.choice([step, step, step, statement(rng, 1)])
    limit = rng.choice([("name", other), ("number", rng.randrange(8))])
    test = rng.choice(COMPARISONS), ("name", name), limit
    return ("while", place, test, body) if rng.random() < 0.7 else ("do", place, body, test)


def places(code: Code, path: tuple[int, ...] = ()) -> Iterator[tuple[tuple[int, ...], Code]]:
    """Every part of a program that is code itself, and the way to it."""
    yield path, code
    for index, part in enumerate(code):
        if isinstance(part, tuple):
            yield from places(part, (*path, index))


def put(code: Code, path: tuple[int, ...], new: Code) -> Code:
    """The code with another part at the end of the way."""
    if not path:
        return new
    first, *rest = path
    return *code[:first], put(code[first], tuple(rest), new), *code[first + 1 :]


ONE: Code = ("number", 1)


def rewritten(rng: Random, code: Code) -> Code:
    """A small change. Some are right, some are wrong, and most are right only sometimes."""
    match code:
        case ("number", number):
            return "number", max(0, min(7, number + rng.choice([-1, 1])))
        case ("name", _):
            return rng.choice([("name", rng.choice("abx")), ("+", code, ("number", 0))])
        case ("cast", _, inner):
            return rng.choice([inner, ("cast", rng.choice(list(WIDTHS)), inner)])
        case ("!" | "~" | "neg", inner):
            return rng.choice([inner, ("+", ("~", inner), ONE), ("-", ("number", 0), inner)])
        case ("?" | "if" | "while" | "do", *_):
            return rng.choice(other_ways(code))
        case ("return", _) | ("all",):
            return code
        case ("ask" | "set" as kind, _, value):
            return rng.choice([(kind, rng.choice("abx"), value), ("all", code, code), ("all",)])
        case ("all", *parts):
            return "all", *rng.sample(parts[:-1], len(parts) - 1), parts[-1]
        case (op, a, b):
            return rng.choice(changed(rng, op, a, b))
    raise AssertionError(code)


def other_ways(code: Code) -> list[Code]:
    """Other ways to write a choice or a loop. Some are right."""
    kind, place, *rest = code
    if kind in ("?", "if"):
        return [(kind, ("!", place), rest[1], rest[0]), (kind, place, rest[1], rest[0]), rest[0]]
    test, body = rest if kind == "while" else reversed(rest)
    nothing: Code = ("all",)
    first, later = ("while", place, test, body), ("do", place, body, test)
    if kind == "do":
        return [first, ("all", body, first)]
    twice = "while", place, test, ("all", body, body)
    return [later, ("if", test, later, nothing), ("if", test, ("all", body, first), nothing), twice]


def changed(rng: Random, op: str, a: Code, b: Code) -> list[Code]:
    """Other ways to write an operator, and other operators."""
    group = next(group for group in GROUPS if op in group)
    ways: list[Code] = [(op, b, a), (rng.choice(group), a, b), (rng.choice(group), a, b)]
    match op:
        case "+":
            ways += [("-", a, ("neg", b)), ("+", ("^", a, b), ("*", ("number", 2), ("&", a, b)))]
        case "-":
            ways += [("+", a, ("+", ("~", b), ONE)), ("neg", ("-", b, a))]
        case "*":
            ways += [("<<", a, ("/", b, ("number", 2))), ("neg", ("*", a, ("neg", b)))]
        case "/":
            ways += [(">>", a, ("/", b, ("number", 2)))]
        case "%":
            ways += [("&", a, ("-", b, ONE)), ("-", a, ("*", ("/", a, b), b))]
        case "&" | "|":
            other = "|" if op == "&" else "&"
            ways += [("~", (other, ("~", a), ("~", b))), ("-", ("+", a, b), (other, a, b))]
        case "^":
            ways += [("-", ("|", a, b), ("&", a, b)), ("+", a, b)]
        case "<" | "<=":
            ways += [("!", (">=" if op == "<" else ">", a, b)), ("<", ("-", a, b), ("number", 0))]
        case "&&" | "||":
            ways += [("&" if op == "&&" else "|", a, b)]
    return ways


def pair(rng: Random, make: Callable[[Random], Program] = program) -> tuple[Program, Program]:
    """A program and one that was made from it with a few small changes."""
    original = make(rng)
    body = original.body
    for _ in range(rng.choice([1, 1, 2, 3])):
        path, code = rng.choice(list(places(body))[1:])
        body = put(body, path, rewritten(rng, code))
    x = rng.choice(list(WIDTHS)) if rng.random() < 0.1 else original.x
    return original, Program(x, body)
