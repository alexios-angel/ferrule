"""Running programs, and the ways in which that can end."""

import os
import signal
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import pytest

import ferrule
from conftest import RECORDED
from ferrule import Definition, Limits, Run, Term
from programs import ENDLESS, count_to


def state(run: Run) -> dict[object, object]:
    """The variables of an IMP program, where it has ended."""
    (cell,) = run.term.findall("<state>")
    variables = cell.args[0].value
    assert isinstance(variables, dict)
    return {name.value: value.value for name, value in variables.items()}


def test_a_program_made_from_data(imp: Definition) -> None:
    run = imp.run(count_to(10))
    assert run.finished
    assert state(run) == {"n": 11}
    assert repr(run).startswith(f"<Run finished after {run.steps} steps: <Term ")
    match run:
        case Run(term, steps, True):
            assert (term, steps) == (run.term, run.steps)
        case _:
            pytest.fail("a run can be matched as well")


@pytest.mark.parametrize("name", ["collatz", "primes", "sum"])
def test_programs_end_where_k_ends(imp: Definition, name: str) -> None:
    start, end = (
        imp.parse_kore((RECORDED / f"imp/results/{name}.imp.{kind}.kore").read_text())
        for kind in ("start", "end")
    )
    lines = (RECORDED / "imp/results.txt").read_text().splitlines()
    steps = next(int(line.split()[1]) for line in lines if line.startswith(f"{name}.imp "))
    run = imp.run(start)
    assert (run.term, run.steps, run.finished) == (end, steps, True)
    assert imp.search(start) == [end]


def test_a_run_goes_on_from_where_it_was(imp: Definition) -> None:
    whole = imp.run(count_to(10))
    first = imp.run(count_to(10), depth=20)
    assert (first.steps, first.finished) == (20, False)
    second = imp.run(first.term)
    assert (second.term, second.steps, second.finished) == (whole.term, whole.steps - 20, True)


def test_input_and_output() -> None:
    simple = Definition.from_kore(RECORDED / "simple/definition.kore")
    start, end = (
        simple.parse_kore((RECORDED / f"simple/results/factorial.simple.{kind}.kore").read_text())
        for kind in ("start", "end")
    )
    (cell,) = start.findall("<k>")
    given = (RECORDED / "simple/programs/factorial.simple.in").read_text()
    # K hands a program its input with exactly one line feed at the end.
    run = simple.run(cell.args[0].args[0], given.rstrip() + "\n")
    assert run.term == end


def test_functions(builtins: Definition) -> None:
    assert builtins.evaluate(("_+Int_", 2, ("_*Int_", 5, 8))).value == 42
    assert builtins.evaluate(("sizeList", [1, "two", b"3"])).value == 3
    with pytest.raises(ferrule.UndefinedError, match="this has no value: "):
        builtins.evaluate(("_/Int_", 1, 0))


def test_functions_inside_collections(builtins: Definition) -> None:
    three = ("_+Int_", 1, 2)
    assert builtins.evaluate([three, [three]]) == builtins.term([3, [3]])
    assert builtins.evaluate({three, 3, 4}) == builtins.term({3, 4})
    assert builtins.evaluate({three: three, 4: 5}) == builtins.term({3: 3, 4: 5})
    with pytest.raises(ferrule.UndefinedError):
        builtins.evaluate({three: 1, 3: 2})


def test_limits(imp: Definition, builtins: Definition) -> None:
    with pytest.raises(ferrule.LimitError, match="the limit on steps was reached"):
        imp.run(ENDLESS, limits=Limits(steps=1000))
    began = time.monotonic()
    with pytest.raises(ferrule.LimitError, match="the limit on time was reached"):
        imp.run(ENDLESS, limits=Limits(seconds=0.2))
    assert 0.1 < time.monotonic() - began < 5
    with pytest.raises(ferrule.LimitError, match="the limit on memory was reached"):
        builtins.evaluate(("_<<Int_", 1, 1 << 40))
    for wrong in (-1.0, float("nan")):
        with pytest.raises(ValueError, match="seconds"):
            imp.run(ENDLESS, limits=Limits(seconds=wrong))


def test_every_error_is_one_of_ours() -> None:
    names = ["DefinitionError", "LimitError", "UndefinedError", "UnknownError", "UnsupportedError"]
    for name in names:
        assert issubclass(getattr(ferrule, name), ferrule.Error)


def test_other_threads_go_on(imp: Definition) -> None:
    """A question that held on to the interpreter would leave no turn to this thread."""
    started = threading.Event()

    def ask() -> None:
        started.set()
        with pytest.raises(ferrule.LimitError):
            imp.run(ENDLESS, limits=Limits(seconds=0.5))

    with ThreadPoolExecutor(1) as pool:
        answer = pool.submit(ask)
        assert started.wait(10)
        turns = 0
        while not answer.done():
            time.sleep(0.01)
            turns += 1
        answer.result()
    assert turns > 5


def test_many_threads_share_a_definition(imp: Definition) -> None:
    def count(limit: int) -> Term:
        return imp.run(imp.term(count_to(limit))).term

    with ThreadPoolExecutor(8) as pool:
        together = list(pool.map(count, range(40)))
    assert together == [count(limit) for limit in range(40)]


@pytest.mark.skipif(os.name == "nt", reason="Windows has no such signals")
def test_ctrl_c_stops_a_run(imp: Definition) -> None:
    timer = threading.Timer(0.2, os.kill, (os.getpid(), signal.SIGINT))
    timer.start()
    began = time.monotonic()
    with pytest.raises(KeyboardInterrupt):
        imp.run(ENDLESS, limits=Limits(seconds=20))
    assert time.monotonic() - began < 10


def test_a_definition_with_a_mistake(tmp_path: Path) -> None:
    file = tmp_path / "wrong.kore"
    file.write_text("[]\nmodule TEST\n  sort SortA{} []\n  sort SortA{} []\nendmodule []\n")
    with pytest.raises(ferrule.DefinitionError, match="declared twice") as caught:
        Definition.from_kore(file)
    assert (caught.value.filename, caught.value.lineno) == (str(file), 4)
    assert caught.value.text == "  sort SortA{} []"
    with pytest.raises(FileNotFoundError):
        Definition.from_kore(tmp_path / "nothing.kore")


def test_the_same_text_is_the_same_definition(imp: Definition) -> None:
    assert Definition.from_kore(RECORDED / "imp/definition.kore") == imp
    text = (RECORDED / "imp/definition.kore").read_text()
    assert Definition.from_kore_text(text) != imp
    assert repr(Definition.from_kore_text(text, "imp")) == "<Definition imp>"
