"""Definitions that come from `.k` files, with nothing that the real K has compiled."""

import pickle
from pathlib import Path

import pytest

from conftest import RECORDED
from ferrule import Definition, DefinitionError, GaveUp, equivalent
from programs import PLUS

IMP = RECORDED / "imp/imp.k"
SUMS = (Path(__file__).parents[2] / "examples/sums.k").read_text()

COUNTER = """
requires "words.k"
module COUNTER
  imports WORDS
  imports INT
  configuration <k> $PGM:Word </k> <n> 0 </n>
  rule <k> up => .K ...</k> <n> N => N +Int 1 </n>
  rule <k> A , B => A ~> B ...</k>
endmodule
"""
WORDS = """
module WORDS
  syntax Word ::= "up" | "stop" | Word "," Word [left]
endmodule
"""


@pytest.fixture(scope="module")
def language() -> Definition:
    return Definition.from_k(IMP)


def test_a_program_runs_from_its_own_text(language: Definition) -> None:
    program = language.parse((RECORDED / "imp/programs/sum.imp").read_text())
    (state,) = language.run(program).term.findall("<state>")
    assert str(state) == "<state> n |-> 0 sum |-> 5050 </state>"


def test_code_has_to_be_parsed(language: Definition) -> None:
    """A str is data, also where somebody may take it for code."""
    for ask in (language.run, language.search, language.always):
        with pytest.raises(TypeError, match=r"^program: expected Pgm, not str$"):
            ask("int n; n = 1;")


def test_terms_look_like_the_language(language: Definition) -> None:
    term = language.parse("(n + 1) + x / 2", "AExp")
    assert str(term) == "n + 1 + x / 2"
    assert str(language.parse("n + (1 + x)", "AExp")) == "n + (1 + x)"
    assert repr(language.term((PLUS, "n", 1))) == "<Term n + 1>"
    assert language.parse_kore(term.to_kore()) == term


def test_a_mistake_is_shown_like_one_in_python(language: Definition) -> None:
    with pytest.raises(DefinitionError) as caught:
        language.parse("int n;\nn = ;\n", file="a.imp")
    error = caught.value
    assert (error.filename, error.lineno, error.offset, error.text) == ("a.imp", 2, 5, "n = ;")
    with pytest.raises(DefinitionError, match="unknown sort 'Nothing'"):
        language.parse("1", "Nothing")
    with pytest.raises(DefinitionError, match="the syntax of programs has no 'KCell'"):
        language.parse("1", "KCell")


def test_a_mistake_in_another_file_names_that_one(tmp_path: Path) -> None:
    (tmp_path / "counter.k").write_text(COUNTER)
    (tmp_path / "words.k").write_text(
        WORDS.replace("endmodule", "  syntax Word ::= Wrod\nendmodule")
    )
    with pytest.raises(DefinitionError) as caught:
        Definition.from_k(tmp_path / "counter.k")
    error = caught.value
    assert (error.filename, error.lineno) == (str(tmp_path / "words.k"), 4)
    assert error.text == "  syntax Word ::= Wrod"


def test_the_files_can_be_data() -> None:
    counter = Definition.from_k_text(COUNTER, "counter.k", files={"words.k": WORDS})
    end = counter.run(counter.parse("up, up, stop, up")).term
    assert "<n> 2 </n>" in str(end)
    with pytest.raises(ValueError, match=r'called "up", only "up_WORDS_Word". With symbol\(up\)'):
        counter.term(("up",))
    # Nothing is read from a disk, not even to make them again.
    again, copy = pickle.loads(pickle.dumps((counter, end)))
    assert again == counter
    assert copy == end
    with pytest.raises(DefinitionError, match="it isn't among the files"):
        Definition.from_k_text(COUNTER, "counter.k")
    with pytest.raises(DefinitionError, match="there is no module 'OTHER'"):
        Definition.from_k_text(WORDS, main="OTHER")


CALLS, MEMORY = "<calls> .List </calls>", "<memory> nowhere </memory>"


@pytest.mark.parametrize(
    ("cell", "instead", "reason"),
    [
        (CALLS, "", "the configuration has no <calls>"),
        (CALLS, "<call> .List </call>", "the configuration has no <calls>"),
        (CALLS, "<calls> ListItem(1) </calls>", "the cell <calls> has something that isn't a call"),
        (CALLS, "<calls> 1 </calls>", "the cell <calls> has something that isn't a call"),
        (MEMORY, "", "the configuration has no <memory>"),
        (MEMORY, "<memory> 1 </memory>", "the memory at the end isn't known"),
    ],
)
def test_calls_and_memory_are_never_ignored(cell: str, instead: str, reason: str) -> None:
    """Otherwise a mistake in a definition could look like a language without calls."""
    assert cell in SUMS
    sums = Definition.from_k_text(SUMS.replace(cell, instead), "sums.k")
    answer = equivalent(sums.parse("x + x"), sums.parse("x * 2"))
    assert isinstance(answer, GaveUp)
    assert reason in answer.reason


def test_a_language_from_kore_has_no_syntax(imp: Definition) -> None:
    with pytest.raises(ValueError, match="loaded from KORE"):
        imp.parse("n + 1")
