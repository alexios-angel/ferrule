"""Another solver gets the questions that Ferrule asks Z3. They must never contradict each other."""

import random
import subprocess
from collections import Counter
from pathlib import Path
from typing import Any

import pytest

from ferrule import Definition, Limits, check_rule, equivalent
from ferrule._solver import z3
from small import pair, rule, small_tree
from test_compilers import Functions, load_tree
from test_equivalence import LOOPS, mistakes

# It has no wheel for Python without the GIL.
cvc5: Any = pytest.importorskip("cvc5")
LIMITS = Limits(seconds=30)
MILLISECONDS = 3000


def with_cvc5(query: str) -> str:
    """What cvc5 says to a question."""
    solver = cvc5.Solver(cvc5.TermManager())
    solver.setOption("tlimit-per", str(MILLISECONDS))
    parser = cvc5.InputParser(solver)
    parser.setStringInput(cvc5.InputLanguage.SMT_LIB_2_6, query, "query")
    answer = ""
    while not (command := parser.nextCommand()).isNull():
        answer += str(command.invoke(solver, parser.getSymbolManager()))
    return answer.strip()


def with_z3(file: Path) -> str:
    """What Z3 says to the same question."""
    command = [z3(), f"-t:{MILLISECONDS}", str(file)]
    return subprocess.run(command, capture_output=True, text=True, check=False).stdout.strip()


def compare(folder: Path) -> Counter[tuple[str, str]]:
    """Asks both solvers all questions in a folder."""
    count: Counter[tuple[str, str]] = Counter()
    for file in sorted(folder.rglob("*.smt2")):
        answers = with_z3(file), with_cvc5(file.read_text())
        assert set(answers) <= {"sat", "unsat", "unknown"}, (file.read_text(), answers)
        assert set(answers) != {"sat", "unsat"}, (file.read_text(), answers)
        count[answers] += 1
    print(count)
    return count


@pytest.fixture(scope="module")
def pcode() -> Definition:
    return Definition.builtin("pcode", division="traps", conversion="smallest")


def test_questions_about_functions(pcode: Definition, tmp_path: Path) -> None:
    tree = load_tree("c-wrapv")
    ours = Functions(pcode, tree)
    wrong = mistakes()
    for name in ours.programs.keys() - LOOPS:
        text = ours.externs + ours.functions[name].text
        for number, code in enumerate((text, text.replace(*wrong.get(name, ("", ""))))):
            equivalent(
                ours.programs[name][pcode],
                tree.parse(code),
                assume=["private_frame"],
                limits=LIMITS,
                save_queries=tmp_path / f"{name}{number}",
            )
    count = compare(tmp_path)
    assert count["unsat", "unsat"] > 20 and count["sat", "sat"] > 20


def test_questions_about_random_programs(tmp_path: Path) -> None:
    rng, tree = random.Random(3), small_tree()
    for number in range(60):
        programs = [tree.parse(one.text()) for one in pair(rng)]
        equivalent(*programs, limits=LIMITS, save_queries=tmp_path / f"pair{number}")
        texts = [one.text() for one in rule(rng)]
        check_rule(tree, *texts, limits=LIMITS, save_queries=tmp_path / f"rule{number}")
    count = compare(tmp_path)
    assert count["unsat", "unsat"] > 20 and count["sat", "sat"] > 20
