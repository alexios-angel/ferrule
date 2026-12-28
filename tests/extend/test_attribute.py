"""What tasks.toml asks of the attribute `commutative`."""

import pytest

from ferrule import Always, Definition, DefinitionError, UndefinedError

RULES = """
module RULES
  imports INT
  imports BOOL
  syntax Exp ::= "start" | "done"
  syntax Int ::= join(Int, Int)     [function, symbol(join)]
               | larger(Int, Int)   [function, symbol(larger)]
               | gap(Int, Int)      [function, symbol(gap)]
               | half(Int)          [function]
  rule join(0, X) => X [commutative]
  rule larger(X, Y) => X requires X >=Int Y [commutative]
  rule gap(X, Y) => X -Int Y requires X >=Int Y [commutative, label(difference)]
  rule gap(_, _) => 0 [owise]
endmodule
"""

SIMPLIFY = """requires "tree.k"
module SIMPLIFY
  imports TREE
  rule A %uBits B => bits(9, width(A)) requires B ==Bits 5p32 [simplification, trusted, {}]
endmodule
"""


@pytest.fixture(scope="module")
def rules() -> Definition:
    return Definition.from_k_text(RULES, "rules.k")


@pytest.mark.parametrize(
    ("call", "wanted"),
    [
        (("join", 0, 7), 7),
        (("join", 7, 0), 7),
        (("larger", 3, 8), 8),
        (("larger", 8, 3), 8),
        (("larger", 3, 3), 3),
        (("gap", 3, 8), 5),
        (("gap", 8, 3), 5),
    ],
)
def test_the_arguments_can_change_places(
    rules: Definition, call: tuple[str, int, int], wanted: int
) -> None:
    assert rules.evaluate(call).value == wanted


def test_other_calls_have_no_value(rules: Definition) -> None:
    with pytest.raises(UndefinedError):
        rules.evaluate(("join", 1, 7))


@pytest.mark.parametrize("attributes", ["commutative", "commutative, symbolic(A)"])
def test_a_simplification_rule_can_have_it(attributes: str) -> None:
    more = Definition.from_k_text(SIMPLIFY.format(attributes), "simplify.k")
    program = more.parse("uint32 f(uint32 a) { return 5 % a == 9; }")
    assert isinstance(more.always(program), Always)


@pytest.mark.parametrize(
    "sentence",
    [
        "rule start => done [commutative]",
        "rule half(X) => X /Int 2 [commutative]",
        'syntax Exp ::= "again" [commutative]',
    ],
)
def test_it_is_refused_where_it_has_no_meaning(sentence: str) -> None:
    text = RULES.replace("endmodule", f"{sentence}\nendmodule")
    with pytest.raises(DefinitionError, match="commutative") as refused:
        Definition.from_k_text(text, "rules.k")
    line = text.splitlines().index(sentence) + 1
    assert (refused.value.filename, refused.value.lineno) == ("rules.k", line)
    assert refused.value.offset == sentence.index("commutative") + 1
