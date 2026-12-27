"""The definitions that come with Ferrule do what real compilers do.

`tests/compilers/record_compilers.py` has recorded what those give.
"""

from collections.abc import Iterator
from functools import cache

import pytest

import x86
from cases import FLOATS, FOLDER, TYPES, Case, recorded
from ferrule import Definition, Term
from formulas import FORMULAS, FormulaCase, formula_cases
from functions import ANSWERS, BUFFER, CONTENTS, EXTERNS, functions, size

LANGUAGES = ["c", "c-wrapv", "cpp", "rust", "java", "javascript"]
STACK = 0x7FF000
Data = tuple[object, ...]
NO_BYTES: Data = ("zeros", {})
# This one gives every NaN the same bits, and a processor doesn't.
NANS = {32: 0x7FC00000, 64: 0x7FF8000000000000}

load_tree = cache(lambda language: Definition.builtin("tree", language=language))


@pytest.fixture(scope="module")
def pcode() -> Definition:
    return Definition.builtin("pcode", division="traps", conversion="smallest")


def value(kind: str, bits: int) -> Data:
    return ("val", ("bits", bits, TYPES[kind]), (kind,))


def operation(case: Case, bits: tuple[int, ...]) -> Data:
    """What the tree works out for a case."""
    left = value(case.left, bits[0])
    match case.name:
        case "cast":
            return ("convert", left, (case.right,))
        case "neg":
            return ("negated", left)
        case "inv" | "not":
            return ("inverted", left)
    return ("apply", (case.name,), left, value(case.right, bits[1]))


def is_right(kind: str, wanted: str, given: Term) -> bool:
    """Whether an outcome is what the compiler gives."""
    if wanted == "!":
        return given.name == "undefined"
    if given.name != "val":
        return False
    bits, given_kind = given.args
    assert isinstance(bits.value, int)
    if wanted == "nan":
        # Without the sign, which the negation of a NaN changes.
        right = bits.value & ~(1 << (TYPES[kind] - 1)) == NANS[TYPES[kind]]
    else:
        right = bits.value == int(wanted, 16)
    return right and str(given_kind) == kind


def results(language: str) -> Iterator[tuple[Case, tuple[int, ...], str, str]]:
    """Every case with its operands, and with the type and the bits that a compiler gives."""
    for key, result in recorded(language).items():
        case = Case(*key)
        # For a number, `!` is a comparison with 0, except in Rust. Whole functions show that.
        if case.name == "not" and (language != "rust" or case.left == "bool"):
            continue
        for bits, wanted in zip(case.inputs(), result.values, strict=True):
            yield case, bits, result.kind, wanted


@pytest.mark.parametrize("language", LANGUAGES)
def test_operators_and_conversions_of_the_tree(language: str) -> None:
    tree = load_tree(language)
    wrong = []
    for case, bits, kind, wanted in results(language):
        given = tree.evaluate(tree.term(operation(case, bits)))
        # The one thing that is left out, with this reason.
        if language == "javascript" and "fractions" in str(given):
            assert case.name == "modulo"
        elif not is_right(kind, wanted, given):
            wrong.append((case, bits, wanted, str(given)))
    assert not wrong, f"{len(wrong)}: {wrong[:5]}"


REGISTER = ("register", 200, 8)


def one_operation(pcode: Definition, case: FormulaCase) -> Term:
    """A function that does one operation and returns."""
    width = case.width // 8
    inputs = [("register", 64, width), ("register", 80, width)][: FORMULAS[case.name].operands]
    out = ("register", 96, case.out)
    code = {0: ("instruction", [(case.name, out, *inputs), ("RETURN", REGISTER)], 4)}
    interface: Data = ("interface", inputs, out, ("register", 32, 8), REGISTER, 0, [])
    return pcode.term(("function", 0, code, interface, {}))


def ending(configuration: Term) -> Term:
    """What is alone in the cell `<k>` in the end."""
    (cell,) = configuration.findall("<k>")
    first, rest = cell.args[0].args
    assert str(rest) == ".K", str(cell)
    return first


def is_result(case: FormulaCase, wanted: str, end: Term) -> bool:
    """Whether an operation ends with what gcc gives."""
    if wanted == "!":
        return end.name == "undefined"
    if end.name != "returned":
        return False
    number = end.args[0].value
    assert isinstance(number, int)
    if case.name.startswith("FLOAT") and number == NANS.get(8 * case.out):
        return int(wanted, 16) & number == number
    return number == int(wanted, 16)


def results_of_pcode() -> Iterator[tuple[FormulaCase, tuple[int, int], str]]:
    """Every operation with its operands and what gcc gives."""
    lines = (line.partition(" =") for line in (FOLDER / "pcode.txt").read_text().splitlines())
    results = {title: rest.split() for title, _, rest in lines}
    for case in formula_cases():
        for bits, wanted in zip(case.inputs(), results[case.title], strict=True):
            yield case, bits, wanted


def test_operations_of_pcode(pcode: Definition) -> None:
    make = cache(lambda case: one_operation(pcode, case))
    wrong = []
    for case, bits, wanted in results_of_pcode():
        operands = [("bits", item, case.width) for item in bits]
        given = operands[: FORMULAS[case.name].operands]
        end = ending(pcode.run(make(case), ("input", given, NO_BYTES, [], NO_BYTES)).term)
        if not is_result(case, wanted, end):
            wrong.append((case, bits, wanted, str(end)))
    assert not wrong, f"{len(wrong)}: {wrong[:5]}"


class Functions:
    """The functions of `functions.c` as p-code of what gcc makes of them, and as trees."""

    def __init__(self, pcode: Definition, tree: Definition) -> None:
        self.functions = functions()
        texts = (FOLDER / "functions.asm").read_text().split("\n\n")
        machine = {text.partition("<")[2].partition(">")[0]: text for text in texts}
        addresses = {name: int(text.split()[0], 16) for name, text in machine.items()}
        self.names = {address: name for name, address in addresses.items()}
        callees = {addresses[n]: self.interface(ps, r) for n, (r, ps) in EXTERNS.items()}
        self.externs = "".join(
            f"extern {addresses[name]} {result} {name}({', '.join(kinds)});\n"
            for name, (result, kinds) in EXTERNS.items()
        )
        self.programs = {
            name: {
                pcode: pcode.term(
                    x86.function(machine[name], self.interface(f.parameters, f.result), callees)
                ),
                tree: tree.parse(self.externs + f.text),
            }
            for name, f in self.functions.items()
        }

    @staticmethod
    def interface(parameters: list[str], result: str) -> Data:
        places = [(size(kind), kind in FLOATS) for kind in parameters]
        return x86.interface(places, None if result == "void" else (size(result), result in FLOATS))

    def given(self, name: str, numbers: list[int]) -> Data:
        """The input that the recorder has used."""
        arguments = [
            ("bits", number + (BUFFER if "*" in kind else 0), 8 * size(kind))
            for kind, number in zip(self.functions[name].parameters, numbers, strict=True)
        ]
        answers: list[Data] = [("answer", ("bits", answer, 32), {}, NO_BYTES) for answer in ANSWERS]
        stack = ("zeros", {x86.RSP[1]: STACK.to_bytes(8, "little")})
        return ("input", arguments, ("zeros", {BUFFER: CONTENTS}), answers, stack)

    def show(self, language: Definition, name: str, end: Term) -> list[str]:
        """The end of a run in the way in which it was recorded."""
        k = ending(end)
        if k.name == "undefined":
            return ["!"]
        (memory,), (calls,) = (end.findall(cell)[0].args for cell in ("<memory>", "<calls>"))
        load = "load(_,_,_,_)_MEMORY_Bits_Memory_Bits_Int_Bool"
        read = language.term((load, memory, ("bits", BUFFER, 64), 256, False))
        content = language.evaluate(read).value
        assert isinstance(content, int)
        assert isinstance(calls.value, list)
        shown = [self.call(*call.args) for call in calls.value]
        return [*shown, self.result(name, k), content.to_bytes(32, "little").hex()]

    def call(self, target: Term, arguments: Term, _: Term) -> str:
        assert isinstance(target.value, int)
        assert isinstance(arguments.value, list)
        return f"{self.names[target.value]}:{','.join(map(hexadecimal, arguments.value))}"

    def result(self, name: str, k: Term) -> str:
        if k.name != "returned":
            return "-" if k.name == "returnedNothing" else str(k)
        kind = self.functions[name].result
        if kind in FLOATS and k.args[0].value == NANS[TYPES[kind]]:
            return "nan"
        return hexadecimal(k.args[0])


def hexadecimal(bits: Term) -> str:
    assert isinstance(bits.value, int)
    return f"{bits.value:x}"


def recorded_calls() -> Iterator[tuple[str, list[int], list[str]]]:
    """A function, its arguments, and what its compiled code does."""
    for line in (FOLDER / "functions.txt").read_text().splitlines():
        key, _, rest = line.partition(" =")
        name, *numbers = key.split()
        yield name, list(map(int, numbers)), rest.split()


@pytest.mark.parametrize("which", ["pcode", "tree"])
def test_whole_functions(pcode: Definition, which: str) -> None:
    tree = load_tree("c")
    language, ours = {"pcode": pcode, "tree": tree}[which], Functions(pcode, tree)
    wrong, count = [], 0
    for name, numbers, wanted in recorded_calls():
        # Machine code does something even where C has no meaning.
        if wanted == ["!"] and which == "pcode":
            continue
        end = language.run(ours.programs[name][language], ours.given(name, numbers)).term
        shown = ours.show(language, name, end)
        count += 1
        if shown != wanted:
            wrong.append((name, numbers, wanted, shown))
    assert not wrong, f"{len(wrong)}: {wrong[:5]}"
    assert count == {"pcode": 1343, "tree": 1410}[which]
