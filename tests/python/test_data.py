"""Turning Python data into terms, and back."""

import enum
from collections.abc import Callable
from dataclasses import dataclass

import pytest

from ferrule import Definition, Term
from programs import ASSIGN, DIVIDE, NO_NAMES, PLUS, THEN, Data, program

VALUES = [False, True, 0, -1, 2**63, -(2**200), "", "é\n\0", b"", bytes(range(256))]


# A constructor whose arguments are machine integers of 8 bits.
USE8 = "use8(_,_)_USES_KItem_MInt_MInt"


@pytest.mark.parametrize("value", VALUES, ids=repr)
def test_plain_values_come_back(builtins: Definition, value: object) -> None:
    term = builtins.term(value)
    assert (term.value, type(term.value)) == (value, type(value))
    assert (term.name, term.args) == (None, ())


def test_collections_come_back(builtins: Definition) -> None:
    one, two = builtins.term(1), builtins.term("two")
    assert builtins.term([1, "two", 1]).value == [one, two, one]
    assert builtins.term({1, "two"}).value == builtins.term(frozenset({"two", 1})).value
    assert builtins.term({1, "two"}).value == {one, two}
    assert builtins.term({1: "two"}).value == {one: two}
    nothing: list[object] = [[], set(), {}]
    assert [builtins.term(empty).value for empty in nothing] == nothing


def test_k_has_its_own_way_to_write_collections(builtins: Definition) -> None:
    assert builtins.term(("ListItem", 1)) == builtins.term([1])
    assert builtins.term(("_Map_", {1: 2}, ("_|->_", 3, 4))) == builtins.term({1: 2, 3: 4})
    assert builtins.term(("_Set_", {1, 2}, {2, 3})) == builtins.term({1, 2, 3})
    with pytest.raises(ValueError, match=r"^data: a key appears twice in this map$"):
        builtins.term(("_Map_", {1: 2}, {1: 3}))


def test_a_place_decides_what_a_value_is(imp: Definition) -> None:
    assignment = imp.term((ASSIGN, "n", 1))
    name, number = assignment.args
    assert (name.sort, name.value) == ("Id", "n")
    assert (number.sort, number.value) == ("Int", 1)
    assert imp.term("n").sort == "String"
    assert imp.term((PLUS, imp.token("Id", "n"), 1)) == imp.term((PLUS, "n", 1))


def test_machine_integers_are_read_both_ways(builtins: Definition) -> None:
    ones, top = builtins.term((USE8, -1, 0x80)).args
    assert (ones.sort, ones.value, top.value) == ("MInt{8}", 255, 128)
    assert builtins.term((USE8, 255, -128)) == builtins.term((USE8, -1, 0x80))
    for wrong in (256, -129):
        with pytest.raises(ValueError, match=rf"^data\[1\]: {wrong} doesn't fit into 8 bits$"):
            builtins.term((USE8, wrong, 0))


class Color(enum.IntEnum):
    """Something that is an int to Python."""

    RED = 3


@dataclass(frozen=True)
class Add:
    """What a decompiler's own classes look like."""

    left: object
    right: object


def as_data(node: object) -> object:
    assert isinstance(node, Add)
    return (PLUS, node.left, node.right)


def test_own_classes(imp: Definition) -> None:
    tree = Add("n", Add(1, Color.RED))
    assert imp.term(tree, default=as_data) == imp.term((PLUS, "n", (PLUS, 1, 3)))
    with pytest.raises(TypeError, match=r"^data\[2\]: can't turn Add into a term; see default=$"):
        imp.term((PLUS, 1, tree))


def same(node: object) -> object:
    return node


def broken(node: object) -> object:
    raise KeyError(node)


def test_a_default_that_goes_wrong(imp: Definition) -> None:
    with pytest.raises(TypeError, match="default= gave back the same object, a Add"):
        imp.term((PLUS, 1, Add(1, 2)), default=same)
    with pytest.raises(KeyError) as caught:
        imp.term((PLUS, 1, Add(1, 2)), default=broken)
    assert caught.value.__notes__ == ["Ferrule was converting data[2]"]
    with pytest.raises(RecursionError, match="data is nested too deeply"):
        imp.term(Add(1, 2), default=lambda node: (PLUS, 1, Add(1, 2)))


WRONG: list[tuple[object, type[Exception], str]] = [
    (("nothing",), ValueError, 'data: the definition has no constructor called "nothing"'),
    ((), TypeError, "data: a tuple has to start with the name of a constructor"),
    ((3, 4), TypeError, "data: a tuple has to start with the name of a constructor"),
    ((PLUS, 1), TypeError, f"data: {PLUS} needs 2 arguments, not 1"),
    ((PLUS, 1, (PLUS, b"x", 2)), TypeError, "data[2][1]: expected AExp, not bytes"),
    ((PLUS, 1, (NO_NAMES,)), TypeError, "data[2]: expected AExp, not Ids"),
    ([1, [None]], TypeError, "data[1][0]: can't turn NoneType into a term; see default="),
    ({1: {"key": 2.5}}, TypeError, "data[1]['key']: can't turn float into a term; see default="),
    ({(PLUS, 1)}, TypeError, f"data[('{PLUS}', 1)]: {PLUS} needs 2 arguments, not 1"),
]


@pytest.mark.parametrize(("data", "error", "message"), WRONG, ids=lambda part: None)
def test_mistakes_name_their_place(
    imp: Definition, data: object, error: type[Exception], message: str
) -> None:
    with pytest.raises(error) as caught:
        imp.term(data)
    assert str(caught.value) == message


def test_words(imp: Definition) -> None:
    with pytest.raises(ValueError, match="there is no sort Word"):
        imp.token("Word", "x")
    with pytest.raises(ValueError, match="the sort Int has no words"):
        imp.token("Int", "1")


def test_deep_data(imp: Definition) -> None:
    """Much deeper than Python's own stack allows for its functions."""
    data: Data = (DIVIDE, 1, 1)
    for _ in range(50_000):
        data = (DIVIDE, data, 1)
    term = imp.term(data)
    depth = 0
    while term.args:
        term, depth = term.args[0], depth + 1
    assert depth == 50_001


def test_terms_of_another_definition(imp: Definition, builtins: Definition) -> None:
    # An input that Ferrule reports has to fit both languages, so this works if the constructors do.
    assert imp.term((PLUS, builtins.term(1), 1)) == imp.term((PLUS, 1, 1))
    with pytest.raises(TypeError, match=r"^data\[1\]: this term belongs to another definition: "):
        builtins.term(("sizeList", imp.term((PLUS, 1, 1))))


def test_constructors(imp: Definition, builtins: Definition) -> None:
    size = builtins.sizeList
    assert (size.name, size.sorts, size.sort) == ("sizeList", ["List"], "Int")
    assert repr(size) == "<Constructor sizeList(List) -> Int>"
    assert size([1, 2]) == builtins.term(("sizeList", [1, 2]))
    assert {"sizeList", "term"} <= set(dir(builtins))
    # A name that Python can't write after a dot works as well.
    plus: Callable[..., Term] = getattr(imp, PLUS)
    assert plus(1, 2) == imp.term((PLUS, 1, 2))
    with pytest.raises(AttributeError, match='no constructor called "sizeTree"'):
        builtins.sizeTree([])
    with pytest.raises(TypeError, match=r"^sizeList needs 1 arguments, not 2$"):
        size([], [])
    with pytest.raises(TypeError, match=r"^sizeList argument 1: expected List, not str$"):
        size("12")


def test_mixing_data_and_terms(imp: Definition) -> None:
    line = imp.term((ASSIGN, "n", (PLUS, "n", 1)))
    lines = imp.term((THEN, line, (THEN, line, (ASSIGN, "n", 7))))
    whole = imp.term(program(["n"], lines))
    assert whole.args[1] == lines
    assert whole.findall(ASSIGN) == [line, imp.term((ASSIGN, "n", 7))]
    assert whole.findall(NO_NAMES) == [imp.term((NO_NAMES,))]
    assert whole.findall(DIVIDE) == []
    with pytest.raises(ValueError, match='no constructor called "nothing"'):
        whole.findall("nothing")
