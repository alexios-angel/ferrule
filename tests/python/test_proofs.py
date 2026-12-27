"""Claims about programs, asked from Python."""

import pytest

from ferrule import Definition, GaveUp, Limits, Proved, Term

COUNT = """module COUNT
  imports INT
  imports BOOL
  configuration <k> $PGM:KItem </k> <n> 0 </n>
  syntax KItem ::= "done" | count(Int)
  rule <k> count(N) => count(N -Int 1) </k> <n> S => S +Int 1 </n> requires N >Int 0
  rule count(N) => done requires N <=Int 0
"""


def count(*claims: str) -> Definition:
    return Definition.from_k_text("\n".join([COUNT, *claims, "endmodule"]), "count.k")


RIGHT = "claim <k> count(N:Int) => done </k> <n> S:Int => S +Int N </n> requires N >=Int 0"


def test_a_claim_about_a_loop_is_proved() -> None:
    assert count(RIGHT).prove() == {"count.k:9": Proved()}


def test_a_wrong_claim_says_where_it_got_stuck() -> None:
    (answer,) = count(RIGHT.replace("requires N >=Int 0", "")).prove().values()
    assert isinstance(answer, GaveUp) and not answer.timed_out
    assert "this can be wrong" in answer.reason
    assert isinstance(answer.configuration, Term)
    assert "done" in str(answer.configuration)
    assert any("N <=Int 0" in condition for condition in answer.conditions), answer.conditions


def test_a_trusted_claim_is_named_in_each_proof_that_uses_it() -> None:
    right = "claim <k> count(3) => done </k> <n> 0 => 3 </n>"
    # It is wrong, and that is what its author vouches for.
    wrong = "claim <k> count(N:Int) => done </k> <n> _ => 3 </n> [trusted]"
    answers = count(right, wrong).prove()
    assert answers == {"count.k:9": Proved(trusted=("count.k:10",))}


def test_no_time_is_no_proof() -> None:
    (answer,) = count(RIGHT).prove(limits=Limits(seconds=0)).values()
    assert isinstance(answer, GaveUp) and answer.timed_out


def test_a_proof_is_neither_true_nor_false() -> None:
    (answer,) = count(RIGHT).prove().values()
    with pytest.raises(TypeError):
        bool(answer)
