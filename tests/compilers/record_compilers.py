#!/usr/bin/env -S uv run --no-project
"""Record what real compilers make of every operator, so that the tests don't need them.

It needs gcc, g++, rustc, a JDK and Bun. The results go into one file for each language, and
`pcode.txt` has what gcc gives for a formula of each p-code operation.
"""

import argparse
import subprocess
import tempfile
from pathlib import Path

from cases import FLOATS, FOLDER, OPERATORS, SIGNED, TYPES, UNSIGNED, Case, cases
from formulas import FORMULAS, formula_cases
from functions import ANSWERS, CONTENTS, Function, functions

SYMBOLS = OPERATORS | {"neg": "-", "inv": "~", "not": "!"}

C_TYPES = {kind: f"{kind}_t" for kind in SIGNED | UNSIGNED}
C_TYPES |= {"bool": "bool", "float32": "float", "float64": "double"}
RUST_TYPES = {kind: kind.replace("uint", "u").replace("int", "i") for kind in SIGNED | UNSIGNED}
RUST_TYPES |= {"bool": "bool", "float32": "f32", "float64": "f64"}
JAVA_TYPES = {"int8": "byte", "int16": "short", "int32": "int", "int64": "long"}
JAVA_TYPES |= {"uint16": "char", "bool": "boolean", "float32": "float", "float64": "double"}

# The undefined behaviour sanitizer calls these functions. Ours leave the operation, so that a
# division by zero doesn't end the program.
CHECKS = """
#include <setjmp.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
static jmp_buf undefined;
#define CHECK(name) LINKAGE void __ubsan_handle_##name(void) { longjmp(undefined, 1); }
CHECK(add_overflow)
CHECK(sub_overflow)
CHECK(mul_overflow)
CHECK(negate_overflow)
CHECK(divrem_overflow)
CHECK(shift_out_of_bounds)
CHECK(float_cast_overflow)
"""
C_NAMES = """
#define LINKAGE
#define AUTO __auto_type
#define KIND(e) _Generic((e), %s)
"""
CPP_NAMES = """
#define LINKAGE extern "C"
#define AUTO auto
#define KIND(e) kind(decltype(e)())
"""
# Every case is a function: it prints the type of the result, and then the results.
C_CASE = """
#define ARRAY(...) {__VA_ARGS__}
static void show_bits(unsigned long long bits, bool is_nan) {
    if (is_nan) printf(" nan"); else printf(" %llx", bits);
}
#define CASE(name, title, A, LEFT, B, RIGHT, expression) \\
    static void name(void) { \\
        static const uint64_t left[] = LEFT, right[] = RIGHT; \\
        A a; B b; \\
        memset(&a, 0, sizeof a); memset(&b, 0, sizeof b); \\
        printf(title " = %s", KIND(expression)); \\
        for (volatile unsigned i = 0; i < sizeof left / 8; i++) \\
            for (volatile unsigned j = 0; j < sizeof right / 8; j++) { \\
                memcpy(&a, &left[i], sizeof a); memcpy(&b, &right[j], sizeof b); \\
                if (setjmp(undefined)) { printf(" !"); continue; } \\
                AUTO result = expression; \\
                unsigned long long bits = 0; \\
                memcpy(&bits, &result, sizeof result); \\
                show_bits(bits, result != result); \\
            } \\
        printf("\\n"); \\
    }
"""


def expression(case: Case, types: dict[str, str], cast: str = "({0}) a") -> str:
    """The case in the syntax of a language."""
    if case.name == "cast":
        return cast.format(types[case.right])
    if not case.right:
        return f"{SYMBOLS[case.name]}a"
    return f"a {SYMBOLS[case.name]} b"


def operands(case: Case) -> tuple[list[int], list[int]]:
    """The bits of the left and the right operands."""
    inputs = case.inputs()
    left = list(dict.fromkeys(input[0] for input in inputs))
    right = list(dict.fromkeys(input[1] for input in inputs)) if len(inputs[0]) == 2 else [0]
    return left, right


def title(case: Case) -> str:
    """How a line of the results starts."""
    return " ".join(part for part in case if part)


def c_array(items: list[int]) -> str:
    """Numbers as a macro's argument."""
    return "ARRAY(" + ", ".join(f"{item:#x}u" for item in items) + ")"


def c_case(index: int, case: Case) -> str:
    """The function for a case."""
    left, right = map(c_array, operands(case))
    right_kind = C_TYPES.get(right_type(case), "uint8_t")
    text = expression(case, C_TYPES)
    kinds = f"{C_TYPES[case.left]}, {left}, {right_kind}, {right}"
    return f'CASE(case{index}, "{title(case)}", {kinds}, {text})'


def c_program(all_cases: list[Case], is_cpp: bool) -> str:
    """A C or C++ program for some cases."""
    if is_cpp:
        names = "\n".join(
            f'static const char *kind({name}) {{ return "{kind}"; }}'
            for kind, name in C_TYPES.items()
        )
        start = CPP_NAMES + CHECKS + names
    else:
        names = ", ".join(f'{name}: "{kind}"' for kind, name in C_TYPES.items())
        start = C_NAMES % names + CHECKS
    functions = [c_case(index, case) for index, case in enumerate(all_cases)]
    calls = "".join(f"case{index}();" for index in range(len(all_cases)))
    return "\n".join([start, C_CASE, *functions, f"int main(void) {{ {calls} }}"])


def right_type(case: Case) -> str:
    """The type of the right operand, if there is one."""
    return "" if case.name == "cast" else case.right


def run(folder: Path, *command: str) -> str:
    """Runs a program in a folder of its own."""
    done = subprocess.run(command, cwd=folder, capture_output=True, text=True, check=False)
    if done.returncode:
        raise SystemExit(f"{command[0]} failed:\n{done.stderr[:4000]}")
    return done.stdout


CHECKED = "signed-integer-overflow,shift,integer-divide-by-zero,float-cast-overflow"
SANITIZE = [f"-fsanitize={CHECKED}", "-w"]


def with_gcc(language: str, folder: Path) -> str:
    """C and C++, with gcc's sanitizer to find what is undefined."""
    is_cpp = language == "cpp"
    source = folder / ("program.cpp" if is_cpp else "program.c")
    source.write_text(c_program(cases(language), is_cpp))
    compiler = ["g++", "-std=c++20"] if is_cpp else ["gcc", "-std=gnu17"]
    options = ["-fwrapv"] if language == "c-wrapv" else []
    run(folder, *compiler, *options, *SANITIZE, "-c", source.name, "-o", "program.o")
    run(folder, compiler[0], "program.o", "-o", "program")
    return run(folder, "./program")


RUST = """
#![allow(warnings, unconditional_panic, arithmetic_overflow)]
use std::panic::{UnwindSafe, catch_unwind};
trait Bits: Copy {
    const KIND: &'static str;
    fn from(bits: u64) -> Self;
    fn show(self) -> String;
}
fn case<A: Bits + UnwindSafe, B: Bits + UnwindSafe, R: Bits>(
    title: &str, left: &[u64], right: &[u64], f: fn(A, B) -> R,
) {
    print!("{title} = {}", R::KIND);
    for &a in left { for &b in right {
        let (a, b) = (A::from(a), B::from(b));
        match catch_unwind(move || f(a, b)) {
            Ok(r) => print!(" {}", r.show()),
            Err(_) => print!(" !"),
        }
    } }
    println!();
}
"""


def rust_type(kind: str, name: str) -> str:
    """How to make a value of a type from its bits, and how to show it."""
    make, show = f"bits as {name}", f'format!("{{:x}}", self as u{TYPES[kind]})'
    if kind in FLOATS:
        make = f"{name}::from_bits(bits as u{TYPES[kind]})"
        show = 'if self.is_nan() { "nan".into() } else { format!("{:x}", self.to_bits()) }'
    if kind == "bool":
        make = "bits != 0"
    return (
        f'impl Bits for {name} {{ const KIND: &\'static str = "{kind}"; '
        f"fn from(bits: u64) -> Self {{ {make} }} fn show(self) -> String {{ {show} }} }}"
    )


def rust_case(case: Case) -> str:
    """The statement for a case."""
    left, right = operands(case)
    text = expression(case, RUST_TYPES, "a as {0}")
    types = RUST_TYPES[case.left], RUST_TYPES.get(right_type(case), "u8")
    function = f"|a: {types[0]}, b: {types[1]}| {text}"
    return f'case("{title(case)}", &{left}, &{right}, {function});'


def with_rustc(_: str, folder: Path) -> str:
    """Rust, where an operation that isn't defined panics."""
    types = [rust_type(kind, name) for kind, name in RUST_TYPES.items()]
    calls = [rust_case(case) for case in cases("rust")]
    main = ["fn main() { std::panic::set_hook(Box::new(|_| {}));", *calls, "}"]
    (folder / "program.rs").write_text("\n".join([RUST.strip(), *types, *main]))
    run(folder, "rustc", "--edition=2021", "-C", "overflow-checks=on", "program.rs")
    return run(folder, "./program")


JAVA = """
class Program {
    static final StringBuilder out = new StringBuilder();
    static String kind(byte r) { return "int8"; }
    static String kind(short r) { return "int16"; }
    static String kind(int r) { return "int32"; }
    static String kind(long r) { return "int64"; }
    static String kind(char r) { return "uint16"; }
    static String kind(boolean r) { return "bool"; }
    static String kind(float r) { return "float32"; }
    static String kind(double r) { return "float64"; }
    static String show(byte r) { return Integer.toHexString(r & 255); }
    static String show(short r) { return Integer.toHexString(r & 65535); }
    static String show(int r) { return Integer.toHexString(r); }
    static String show(long r) { return Long.toHexString(r); }
    static String show(char r) { return Integer.toHexString(r); }
    static String show(boolean r) { return r ? "1" : "0"; }
    static String show(float r) {
        return r != r ? "nan" : Integer.toHexString(Float.floatToRawIntBits(r));
    }
    static String show(double r) {
        return r != r ? "nan" : Long.toHexString(Double.doubleToRawLongBits(r));
    }
"""


def with_java(_: str, folder: Path) -> str:
    """Java, where a division by zero throws."""
    lines, calls = [JAVA], []

    def make(kind: str, name: str) -> str:
        if kind == "bool":
            return f"{name} != 0"
        if kind in FLOATS:
            of_int = "Float.intBitsToFloat((int) {})", "Double.longBitsToDouble({})"
            return of_int[kind == "float64"].format(name)
        return f"({JAVA_TYPES[kind]}) {name}"

    for index, case in enumerate(cases("java")):
        numbers = [", ".join(f"{item:#x}L" for item in items) for items in operands(case)]
        other = right_type(case) or "int8"
        text = expression(case, JAVA_TYPES)
        lines.append(
            f"static void case{index}() {{ String kind = null; StringBuilder all = new "
            f"StringBuilder(); for (long x : new long[] {{{numbers[0]}}}) for (long y : new "
            f"long[] {{{numbers[1]}}}) {{ {JAVA_TYPES[case.left]} a = {make(case.left, 'x')}; "
            f"{JAVA_TYPES[other]} b = {make(other, 'y')}; try {{ var r = {text}; kind = kind(r); "
            f'all.append(" ").append(show(r)); }} catch (ArithmeticException e) {{ '
            f'all.append(" !"); }} }} System.out.println("{title(case)} = " + kind + all); }}'
        )
        calls.append(f"case{index}();")
    lines.append(f"public static void main(String[] args) {{ {' '.join(calls)} }} }}")
    (folder / "Program.java").write_text("\n".join(lines))
    run(folder, "javac", "Program.java")
    return run(folder, "java", "-Xmx512m", "Program")


def with_bun(_: str, folder: Path) -> str:
    """JavaScript."""
    lines = [
        "const memory = new DataView(new ArrayBuffer(8));",
        "const make = (bits) => { memory.setBigUint64(0, bits); return memory.getFloat64(0); };",
        "const show = (r) => { if (typeof r === 'boolean') return r ? '1' : '0';"
        " if (r !== r) return 'nan'; memory.setFloat64(0, r);"
        " return memory.getBigUint64(0).toString(16); };",
        "const run = (title, left, right, f) => { let out = title + ' = '; let kind;"
        " const all = left.flatMap((a) => right.map((b) => { const r = f(make(a), make(b));"
        " kind = typeof r === 'boolean' ? 'bool' : 'float64'; return show(r); }));"
        " console.log(title + ' = ' + [kind, ...all].join(' ')); };",
    ]
    for case in cases("javascript"):
        numbers = ["[" + ", ".join(f"{item}n" for item in items) + "]" for items in operands(case)]
        text = expression(case, {})
        lines.append(f'run("{title(case)}", {", ".join(numbers)}, (a, b) => {text});')
    (folder / "program.js").write_text("\n".join(lines))
    return run(folder, "bun", "program.js")


def for_pcode(_: str, folder: Path) -> str:
    """What each p-code operation should give, by a formula in C."""
    lines = [
        "#include <math.h>\n#include <stdbool.h>\n#include <stdint.h>\n#include <stdio.h>\n"
        "#include <string.h>\ntypedef unsigned __int128 wide; typedef __int128 swide;",
        "static float f32(uint64_t b) { uint32_t n = b; float f; memcpy(&f, &n, 4); return f; }",
        "static double f64(uint64_t b) { double f; memcpy(&f, &b, 8); return f; }",
        "static uint64_t b32(float f) { uint32_t n; memcpy(&n, &f, 4); return n; }",
        "static uint64_t b64(double f) { uint64_t n; memcpy(&n, &f, 8); return n; }",
        "static int absent; static int none(void) { absent = 1; return 0; }",
        "static void show(uint64_t r, unsigned bytes) {"
        ' if (absent) { printf(" !"); absent = 0; return; }'
        " if (bytes < 8) r &= (1ull << 8 * bytes) - 1;"
        ' printf(" %llx", (unsigned long long) r); }',
        "#define CHECK(condition) !(condition) ? none() :",
        "int main(void) {",
    ]
    for case in formula_cases():
        formula = FORMULAS[case.name]
        lines.append(f'printf("{case.title} =");')
        for a, b in case.inputs():
            text = formula.text.format(w=case.width, h=2 * case.width)
            lines.append(
                f"{{ typedef uint{case.width}_t U; typedef int{case.width}_t S; "
                f"const uint64_t A = {a:#x}u, B = {b:#x}u; const U a = A, b = B; "
                f"const S sa = (S) a, sb = (S) b; (void) sa; (void) sb; "
                f"show({text}, {case.out}); }}"
            )
        lines.append('printf("\\n");')
    (folder / "program.c").write_text("\n".join([*lines, "}"]))
    run(folder, "gcc", "-w", "-std=gnu17", "program.c", "-o", "program", "-lm")
    return run(folder, "./program")


HARNESS = """
static uint8_t buffer[32];
static const int32_t answers[] = {%s};
static int asked, quiet;
int32_t ask(int32_t a) { if (!quiet) printf(" ask:%%x", a); return answers[asked++]; }
void tell(int32_t a, int32_t b) { if (!quiet) printf(" tell:%%x,%%x", a, b); }
static void begin(void) {
    static const uint8_t contents[] = {%s};
    memcpy(buffer, contents, 32);
    asked = 0;
}
static void show(const void *result, size_t size) {
    unsigned long long bits = 0;
    memcpy(&bits, result, size);
    printf(" %%llx ", bits);
}
static void end(void) { for (int i = 0; i < 32; i++) printf("%%02x", buffer[i]); }
"""
TYPEDEFS = "\n".join(
    f"typedef {name} {kind};" for kind, name in C_TYPES.items() if kind not in {"bool"}
)
PROTOTYPES = "extern int32_t ask(int32_t); extern void tell(int32_t, int32_t);"
FLAGS = ["-w", "-std=gnu17", "-fno-stack-protector", "-fcf-protection=none", "-no-pie"]
# The lifter in the tests knows no vectors, and a loop shouldn't become a call of `strlen`.
FLAGS += ["-fno-tree-vectorize", "-fno-tree-slp-vectorize", "-fno-asynchronous-unwind-tables"]
FLAGS += ["-fno-tree-loop-distribute-patterns"]


def one_call(function: Function, input: tuple[int, ...]) -> str:
    """Calls a function twice. The first one only says whether that is defined."""
    pairs = zip(function.parameters, input, strict=True)
    arguments = ", ".join(argument(*pair) for pair in pairs)
    call = f"{function.name}({arguments})"
    if function.result == "void":
        shown = f'{call}; printf(" - ");'
    else:
        shown = f"{c_type(function.result)} r = {call}; "
        shown += 'if (r != r) printf(" nan "); else show(&r, sizeof r);'
    return (
        f'printf("{function.name} {" ".join(map(str, input))} =");'
        ' begin(); if (setjmp(undefined)) { quiet = 0; puts(" !"); } else {'
        f' quiet = 1; ub_{call}; quiet = 0; begin(); {shown} end(); puts(""); }}'
    )


def main_program(names: dict[str, Function]) -> str:
    """Calls every function with each of its inputs, if they are defined for it."""
    given, contents = (", ".join(map(str, numbers)) for numbers in (ANSWERS, CONTENTS))
    lines = [CHECKS.replace("LINKAGE", ""), HARNESS % (given, contents)]
    for name, function in names.items():
        types = ", ".join(c_type(kind) for kind in function.parameters)
        lines += [f"{c_type(function.result)} {prefix}{name}({types});" for prefix in ("", "ub_")]
    calls = [
        one_call(function, input) for function in names.values() for input in function.inputs()
    ]
    return "\n".join([*lines, "int main(void) {", *calls, "}"])


def c_type(kind: str) -> str:
    """The name of a type in C."""
    return "void" if kind == "void" else C_TYPES[kind.rstrip("*")] + "*" * kind.count("*")


def argument(kind: str, value: int) -> str:
    """The C expression for an argument."""
    if "*" in kind:
        return f"({c_type(kind)}) (buffer + {value})"
    if kind in FLOATS:
        bits = "uint32_t" if kind == "float32" else "uint64_t"
        return f"(union {{ {bits} n; {c_type(kind)} f; }}) {{ {value:#x}u }}.f"
    return f"({c_type(kind)}) {value:#x}u"


def for_functions(_: str, folder: Path) -> str:
    """Whole functions: what gcc compiles them to, and what they do."""
    names = functions()
    start = f"#include <stdbool.h>\n#include <stdint.h>\n{TYPEDEFS}\n{PROTOTYPES}\n"
    texts = [function.text for function in names.values()]
    (folder / "plain.c").write_text(start + "\n".join(texts))
    renamed = [
        text.replace(f"{name}(", f"ub_{name}(", 1) for name, text in zip(names, texts, strict=True)
    ]
    (folder / "checked.c").write_text(start + "\n".join(renamed))
    (folder / "main.c").write_text(main_program(names))
    run(folder, "gcc", *FLAGS, *SANITIZE, "-c", "checked.c")
    run(folder, "gcc", *FLAGS, "-O2", "-c", "plain.c")
    run(folder, "gcc", *FLAGS, "main.c", "plain.o", "checked.o", "-o", "program")
    dump = run(folder, "objdump", "-d", "-M", "intel", "--no-show-raw-insn", "program")
    wanted = {*names, "ask", "tell"}
    parts = [
        part for part in dump.split("\n\n") if part.partition("<")[2].partition(">")[0] in wanted
    ]
    (FOLDER / "functions.asm").write_text("\n\n".join(part.strip() for part in parts) + "\n")
    return run(folder, "./program")


RECORDERS = {
    "c": with_gcc,
    "c-wrapv": with_gcc,
    "cpp": with_gcc,
    "rust": with_rustc,
    "java": with_java,
    "javascript": with_bun,
    "pcode": for_pcode,
    "functions": for_functions,
}


def main() -> None:
    """Records the languages that are asked for, or all of them."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("languages", nargs="*", choices=[[], *RECORDERS], metavar="LANGUAGE")
    for language in parser.parse_args().languages or RECORDERS:
        with tempfile.TemporaryDirectory() as folder:
            results = RECORDERS[language](language, Path(folder))
        (FOLDER / f"{language}.txt").write_text(results)
        print(f"{language}: {len(results.splitlines())} cases, {len(results) // 1000} kB")


if __name__ == "__main__":
    main()
