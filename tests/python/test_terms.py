"""Terms as Python values: compared, hashed, taken apart, printed and pickled."""

import copy
import pickle
import subprocess
import sys

import pytest

from ferrule import Definition, DefinitionError, Term
from programs import ASSIGN, PLUS, count_to


def test_equal_terms_are_equal_in_every_way(imp: Definition) -> None:
    one, other = (imp.term((PLUS, "n", 1)) for _ in range(2))
    assert one == other
    assert hash(one) == hash(other)
    assert one != imp.term((PLUS, "n", 2))
    assert one != (PLUS, "n", 1)
    # What a run gives is stored elsewhere, and is still equal.
    assert imp.evaluate(one) == one
    assert len({one, other, imp.evaluate(one)}) == 1


def test_a_match_takes_terms_apart(imp: Definition) -> None:
    match imp.term((ASSIGN, "n", (PLUS, "n", 1))):
        case Term("_=_;_IMP-SYNTAX_Stmt_Id_AExp", (target, Term(name, (left, right)))):
            assert (target.value, name, left, right.value) == ("n", PLUS, target, 1)
        case other:
            pytest.fail(repr(other))


def test_terms_of_two_definitions_are_never_equal(imp: Definition, builtins: Definition) -> None:
    assert imp.term(1) != builtins.term(1)
    assert imp.term(1).definition is not imp
    assert imp.term(1).definition == imp


def test_printing(imp: Definition) -> None:
    term = imp.term((PLUS, "n", 1))
    assert str(term) == term.to_kore()
    assert imp.parse_kore(str(term)) == term
    assert repr(imp.term(7)) == r'<Term \dv{SortInt{}}("7")>'
    long = repr(imp.term("x" * 1000))
    assert long.endswith("...>")
    assert len(long) < 250


def test_a_mistake_in_kore_has_its_place(imp: Definition) -> None:
    with pytest.raises(DefinitionError) as caught:
        imp.parse_kore('\\dv{SortInt{}}("1")\n  \\dv{SortNothing{}}("2")')
    error = caught.value
    assert isinstance(error, SyntaxError)
    assert (error.filename, error.lineno, error.text) == ("<kore>", 2, '  \\dv{SortNothing{}}("2")')


def test_copies_and_pickles(imp: Definition) -> None:
    term = imp.term(count_to(3))
    assert copy.deepcopy(term) == term
    again, definition = pickle.loads(pickle.dumps((term, imp)))
    assert (again, definition) == (term, imp)
    assert again.definition == definition


def test_collections_are_pickled_whole(builtins: Definition) -> None:
    three = ("_+Int_", 1, 2)
    for data in ([1, [2]], [three], {three, 3}, {three: [three]}, ("Set:in", 1, {three})):
        term = builtins.term(data)
        assert pickle.loads(pickle.dumps(term)) == term


def test_another_process_reads_a_pickle(imp: Definition) -> None:
    code = "import pickle, sys; print(pickle.load(sys.stdin.buffer).args[1].value)"
    data = pickle.dumps(imp.term((PLUS, "n", 41)))
    done = subprocess.run([sys.executable, "-c", code], input=data, capture_output=True, check=True)
    assert done.stdout.strip() == b"41"
