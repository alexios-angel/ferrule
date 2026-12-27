"""Terms in KORE that apply each of K's built-in operations to edge values."""

import itertools
import random
import re
from collections.abc import Iterator, Sequence

# K's manual promises machine integers of 64 and 256 bits. Most operations take 8 and 32 as well.
WIDTHS = (8, 32, 64, 256)
STRINGS = ["", "a", "b", "abcabc", "bc", "c", "42", "-7", "+5", "ff", "0x1F", " 1", "\n"]
INTEGERS = [0, 1, 2, 3, -1, 7, 8, 63, 64, 100, 255, 256, 2**31, 2**63, 2**64, 2**70 + 5]
BYTES = [b"", b"\0", b"\xff", b"\x01\x02\x03", b"\x80\0\0\0", bytes(range(9))]

# Operations that give a different answer each time, or that ask the system for something.
UNPREDICTABLE = re.compile(r"IO\.|INT\.s?rand|STRING\.uuid|\.choice|KREFLECTION|FLOAT|[Ff]loat")
# Each operation is tried this often with the first FEW values of each sort, and as often with all
# of them. The first ones are small, because most places in a short text or list are.
CASES = 60
FEW = 5


def literal(sort: str, text: str) -> str:
    """A value in KORE. One with special characters is written in codes, which are always right."""
    if not text.isascii() or not text.isprintable() or set(text) & {'"', "\\"}:
        text = "".join(f"\\x{ord(character):02x}" for character in text)
    return f'\\dv{{{sort}}}("{text}")'


def plain_values() -> dict[str, list[str]]:
    """The values of the sorts that hold no other terms."""
    integers = INTEGERS + [-value for value in INTEGERS if value > 1]
    return {
        "SortBool{}": [literal("SortBool{}", text) for text in ("true", "false")],
        "SortInt{}": [literal("SortInt{}", str(value)) for value in integers],
        "SortString{}": [literal("SortString{}", text) for text in STRINGS],
        "SortBytes{}": [literal("SortBytes{}", text.decode("latin-1")) for text in BYTES],
        "SortId{}": [literal("SortId{}", text) for text in ("x", "foo_1")],
        "SortEndianness{}": [f"Lbl{name}Bytes{{}}()" for name in ("littleEndian", "bigEndian")],
        "SortSignedness{}": [f"Lbl{name}Bytes{{}}()" for name in ("signed", "unsigned")],
    }


def machine_integers(width: int) -> tuple[str, list[str]]:
    """They come from integers, because K misreads its own literals of more than 64 bits."""
    half = 2 ** (width - 1)
    numbers = [0, 1, 2, 3, 7, 8, width - 1, width, half - 1, half, half + 1, 2 * half - 1]
    make = f"LblInt2MInt'LParUndsRParUnds'MINT'Unds'MInt'Unds'Int{{Sort{width}{{}}}}"
    values = [f"{make}({literal('SortInt{}', str(n))})" for n in dict.fromkeys(numbers)]
    return f"SortMInt{{Sort{width}{{}}}}", values


def collections(unit: str, concat: str, elements: list[str]) -> list[str]:
    """Collections with up to three of these elements."""
    found = [f"{unit}{{}}()", *elements[:3]]
    for size in (2, 3):
        for chosen in itertools.combinations(elements, size):
            found.append(f"\\left-assoc{{}}({concat}{{}}({', '.join(chosen)}))")
    return found


def edge_values() -> dict[str, list[str]]:
    """The values with which each operation is tried, by sort."""
    values = plain_values() | dict(machine_integers(width) for width in WIDTHS)
    items = [f"inj{{SortInt{{}}, SortKItem{{}}}}({value})" for value in values["SortInt{}"][:4]]
    items.append(f"inj{{SortString{{}}, SortKItem{{}}}}({values['SortString{}'][1]})")
    values["SortKItem{}"] = items
    values["SortK{}"] = ["dotk{}()"] + [f"kseq{{}}({value}, dotk{{}}())" for value in items[:3]]

    elements = [f"LblListItem{{}}({value})" for value in items[:4]]
    values["SortList{}"] = collections("Lbl'Stop'List", "Lbl'Unds'List'Unds'", elements)
    elements = [f"LblSetItem{{}}({value})" for value in items[:4]]
    values["SortSet{}"] = collections("Lbl'Stop'Set", "Lbl'Unds'Set'Unds'", elements)

    pairs = [(0, 1), (1, 2), (2, 2), (3, 4)]
    entry = "Lbl'UndsPipe'-'-GT-Unds'{}"
    entries = [f"{entry}({items[key]}, {items[value]})" for key, value in pairs]
    values["SortMap{}"] = collections("Lbl'Stop'Map", "Lbl'Unds'Map'Unds'", entries)
    values["SortMap{}"].append(f"{entry}({items[0]}, {items[2]})")
    return values


def fill(sort: str, replace: dict[str, str]) -> str:
    """Put sorts in the place of parameters."""
    return re.sub(r"\bSort\w+", lambda found: replace.get(found[0], found[0]), sort)


def signatures(operation: Sequence[str]) -> Iterator[tuple[str, list[str], str]]:
    """An operation as it is called, with its sorts, for each choice of its parameters."""
    name, declared, args, result = operation
    parameters = declared.split(", ") if declared else []
    # A parameter is either any sort at all or the width of a machine integer.
    sorts = ["SortInt{}"] if parameters == ["SortSort"] else [f"Sort{n}{{}}" for n in WIDTHS]
    for choice in itertools.product(sorts, repeat=len(parameters)):
        replace = dict(zip(parameters, choice, strict=True))
        needs = [fill(sort, replace) for sort in args.split(", ") if sort]
        yield f"{name}{{{', '.join(choice)}}}", needs, fill(result, replace)


def applications(call: str, values: list[list[str]], result: str) -> Iterator[str]:
    """An operation applied to some combinations of these values, each as a KItem."""
    combinations = list(itertools.product(*values))
    # The same ones every time, and few enough to be quick.
    random.Random(call).shuffle(combinations)
    for chosen in combinations[:CASES]:
        term = f"{call}({', '.join(chosen)})"
        yield term if result == "SortKItem{}" else f"inj{{{result}, SortKItem{{}}}}({term})"


def cases(
    operation: Sequence[str], values: dict[str, list[str]]
) -> Iterator[tuple[str, list[str]]]:
    """An operation as it is called, and its applications to edge values, for each width."""
    for call, sorts, result in signatures(operation):
        every = [values[sort] for sort in sorts]
        few = [some[:FEW] for some in every]
        found = [*applications(call, few, result), *applications(call, every, result)]
        yield call, list(dict.fromkeys(found))


def terms(definition: str) -> Iterator[tuple[str, list[str]]]:
    """Some applications of every built-in operation in a definition."""
    values = edge_values()
    pattern = r"hooked-symbol (\S+?)\{([^}]*)\}\((.*?)\) : (\S+) \[.*?hook\{\}\(\"([^\"]+)\"\)"
    for *operation, hook in re.findall(pattern, definition):
        if not UNPREDICTABLE.search(hook):
            yield from cases(operation, values)
