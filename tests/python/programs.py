"""Programs in the IMP language, as the data that a decompiler would build."""

from collections.abc import Sequence

# K makes up these names from the syntax. A definition that is meant for data gives its own.
PROGRAM = "int_;__IMP-SYNTAX_Pgm_Ids_Stmt"
NAMES = "_,__IMP-SYNTAX_Ids_Id_Ids"
NO_NAMES = '.List{"_,__IMP-SYNTAX_Ids_Id_Ids"}_Ids'
THEN = "___IMP-SYNTAX_Stmt_Stmt_Stmt"
ASSIGN = "_=_;_IMP-SYNTAX_Stmt_Id_AExp"
WHILE = "while(_)__IMP-SYNTAX_Stmt_BExp_Block"
BLOCK = "{_}_IMP-SYNTAX_Block_Stmt"
EMPTY = "{}_IMP-SYNTAX_Block"
PLUS = "_+__IMP-SYNTAX_AExp_AExp_AExp"
DIVIDE = "_/__IMP-SYNTAX_AExp_AExp_AExp"
AT_MOST = "_<=__IMP-SYNTAX_BExp_AExp_AExp"

type Data = tuple[object, ...]


def program(names: Sequence[str], body: object) -> Data:
    """Declares the names, and then does what the body says."""
    declared: Data = (NO_NAMES,)
    for name in reversed(names):
        declared = (NAMES, name, declared)
    return (PROGRAM, declared, body)


def count_to(limit: int) -> Data:
    """Counts up from zero to one more than the limit."""
    step = (ASSIGN, "n", (PLUS, "n", 1))
    return program(["n"], (WHILE, (AT_MOST, "n", limit), (BLOCK, step)))


ENDLESS = program([], (WHILE, True, (EMPTY,)))
