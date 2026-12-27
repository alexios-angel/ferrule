// Ghidra's p-code, written from its public reference:
// https://ghidra.re/ghidra_docs/languages/html/pcoderef.html
//
// The reference leaves some things open, and those end in `unspecified`. In two places it contradicts
// IEEE 754, which is followed here: a float that is too large becomes an infinity and not NaN, and
// FLOAT_NOTEQUAL is true if one side is NaN.

requires "observe.k"
requires "target.k"

module PCODE-SYNTAX
  imports INT-SYNTAX
  imports STRING-SYNTAX
  imports BITS
  imports LIST
  imports MAP

  // An offset and a size in bytes. A constant has its value in place of the offset. `stack` counts
  // from the stack pointer. It isn't a space of p-code, and only an interface can use it.
  syntax Varnode ::= "register" "(" Int "," Int ")" [symbol(register)]
                   | "unique"   "(" Int "," Int ")" [symbol(unique)]
                   | "ram"      "(" Int "," Int ")" [symbol(ram)]
                   | "const"    "(" Int "," Int ")" [symbol(const)]
                   | "stack"    "(" Int "," Int ")" [symbol(stack)]

  // The output comes first, as in `out = a + b`.
  syntax Compute ::= "INT_ADD"         "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_ADD)]
                   | "INT_SUB"         "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_SUB)]
                   | "INT_MULT"        "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_MULT)]
                   | "INT_AND"         "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_AND)]
                   | "INT_OR"          "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_OR)]
                   | "INT_XOR"         "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_XOR)]
                   | "INT_LEFT"        "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_LEFT)]
                   | "INT_RIGHT"       "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_RIGHT)]
                   | "INT_SRIGHT"      "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_SRIGHT)]
                   | "INT_EQUAL"       "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_EQUAL)]
                   | "INT_NOTEQUAL"    "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_NOTEQUAL)]
                   | "INT_LESS"        "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_LESS)]
                   | "INT_LESSEQUAL"   "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_LESSEQUAL)]
                   | "INT_SLESS"       "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_SLESS)]
                   | "INT_SLESSEQUAL"  "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_SLESSEQUAL)]
                   | "INT_CARRY"       "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_CARRY)]
                   | "INT_SCARRY"      "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_SCARRY)]
                   | "INT_SBORROW"     "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_SBORROW)]
                   | "BOOL_AND"        "(" Varnode "," Varnode "," Varnode ")" [symbol(BOOL_AND)]
                   | "BOOL_OR"         "(" Varnode "," Varnode "," Varnode ")" [symbol(BOOL_OR)]
                   | "BOOL_XOR"        "(" Varnode "," Varnode "," Varnode ")" [symbol(BOOL_XOR)]
                   | "PIECE"           "(" Varnode "," Varnode "," Varnode ")" [symbol(PIECE)]
                   | "FLOAT_ADD"       "(" Varnode "," Varnode "," Varnode ")" [symbol(FLOAT_ADD)]
                   | "FLOAT_SUB"       "(" Varnode "," Varnode "," Varnode ")" [symbol(FLOAT_SUB)]
                   | "FLOAT_MULT"      "(" Varnode "," Varnode "," Varnode ")" [symbol(FLOAT_MULT)]
                   | "FLOAT_DIV"       "(" Varnode "," Varnode "," Varnode ")" [symbol(FLOAT_DIV)]
                   | "FLOAT_EQUAL"     "(" Varnode "," Varnode "," Varnode ")" [symbol(FLOAT_EQUAL)]
                   | "FLOAT_NOTEQUAL"  "(" Varnode "," Varnode "," Varnode ")" [symbol(FLOAT_NOTEQUAL)]
                   | "FLOAT_LESS"      "(" Varnode "," Varnode "," Varnode ")" [symbol(FLOAT_LESS)]
                   | "FLOAT_LESSEQUAL" "(" Varnode "," Varnode "," Varnode ")" [symbol(FLOAT_LESSEQUAL)]
                   | "INT_DIV"         "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_DIV)]
                   | "INT_REM"         "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_REM)]
                   | "INT_SDIV"        "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_SDIV)]
                   | "INT_SREM"        "(" Varnode "," Varnode "," Varnode ")" [symbol(INT_SREM)]
  syntax Compute ::= "COPY"        "(" Varnode "," Varnode ")" [symbol(COPY)]
                   | "CAST"        "(" Varnode "," Varnode ")" [symbol(CAST)]
                   | "INT_ZEXT"    "(" Varnode "," Varnode ")" [symbol(INT_ZEXT)]
                   | "INT_SEXT"    "(" Varnode "," Varnode ")" [symbol(INT_SEXT)]
                   | "INT_2COMP"   "(" Varnode "," Varnode ")" [symbol(INT_2COMP)]
                   | "INT_NEGATE"  "(" Varnode "," Varnode ")" [symbol(INT_NEGATE)]
                   | "BOOL_NEGATE" "(" Varnode "," Varnode ")" [symbol(BOOL_NEGATE)]
                   | "POPCOUNT"    "(" Varnode "," Varnode ")" [symbol(POPCOUNT)]
                   | "LZCOUNT"     "(" Varnode "," Varnode ")" [symbol(LZCOUNT)]
                   | "FLOAT_NAN"   "(" Varnode "," Varnode ")" [symbol(FLOAT_NAN)]
                   | "FLOAT_NEG"   "(" Varnode "," Varnode ")" [symbol(FLOAT_NEG)]
                   | "FLOAT_ABS"   "(" Varnode "," Varnode ")" [symbol(FLOAT_ABS)]
                   | "FLOAT_SQRT"  "(" Varnode "," Varnode ")" [symbol(FLOAT_SQRT)]
                   | "FLOAT_CEIL"  "(" Varnode "," Varnode ")" [symbol(FLOAT_CEIL)]
                   | "FLOAT_FLOOR" "(" Varnode "," Varnode ")" [symbol(FLOAT_FLOOR)]
                   | "FLOAT_ROUND" "(" Varnode "," Varnode ")" [symbol(FLOAT_ROUND)]
                   | "INT2FLOAT"   "(" Varnode "," Varnode ")" [symbol(INT2FLOAT)]
                   | "FLOAT2FLOAT" "(" Varnode "," Varnode ")" [symbol(FLOAT2FLOAT)]
                   | "FLOAT_TRUNC" "(" Varnode "," Varnode ")" [symbol(FLOAT_TRUNC)]
  syntax Compute ::= "SUBPIECE" "(" Varnode "," Varnode "," Varnode ")"           [symbol(SUBPIECE)]
                   | "PTRSUB" "(" Varnode "," Varnode "," Varnode ")"             [symbol(PTRSUB)]
                   | "PTRADD" "(" Varnode "," Varnode "," Varnode "," Varnode ")" [symbol(PTRADD)]
                   | "LOAD" "(" Varnode "," String "," Varnode ")"                [symbol(LOAD)]
  syntax Op ::= Compute
              | "STORE" "(" String "," Varnode "," Varnode ")"                    [symbol(STORE)]
              | "BRANCH" "(" Varnode ")"                                          [symbol(BRANCH)]
              | "CBRANCH" "(" Varnode "," Varnode ")"                             [symbol(CBRANCH)]
              | "BRANCHIND" "(" Varnode ")"                                       [symbol(BRANCHIND)]
              | "CALL" "(" Varnode ")"                                            [symbol(CALL)]
              | "CALLIND" "(" Varnode ")"                                         [symbol(CALLIND)]
              | "RETURN" "(" Varnode ")"                                          [symbol(RETURN)]
              // Its output, if any, its number, and its inputs.
              | "CALLOTHER" "(" List "," Int "," List ")"                         [symbol(CALLOTHER)]
              // An operation that comes from another address than its instruction.
              | "at" "(" Int "," Op ")"                                           [symbol(at)]

  // Its operations, and the address of the one after it.
  syntax Instruction ::= "instruction" "(" List "," Int ")" [symbol(instruction)]

  // How to call a function: its parameters, its result, the stack pointer, where the address to
  // return to is, how many bytes returning takes from the stack, and what keeps its value.
  syntax Interface ::= "interface" "(" List "," Return "," Varnode "," Varnode "," Int "," List ")"
                       [symbol(interface)]
  syntax Return ::= Varnode
                  | "nothing" [symbol(nothing)]

  // The address where it starts, its instructions by their address, its interface, and those of the
  // functions that it calls by their address.
  syntax Function ::= "function" "(" Int "," Map "," Interface "," Map ")" [symbol(function)]

  // For questions about a piece of code: the address where it starts, and its instructions. It has the
  // registers and the memory that it is given, and ends where it jumps out, calls or returns.
  syntax Function ::= "block" "(" Int "," Map ")" [symbol(block)]
  // The same function or piece of code with another result: what this place has at the end.
                    | "watch" "(" Function "," Varnode ")" [symbol(watch)]
endmodule

module PCODE
  imports PCODE-SYNTAX
  imports OBSERVE
  imports TARGET
  imports FLOAT-BITS
  imports BOOL
  imports K-EQUAL

  configuration
    <pcode>
      <k> begin($PGM:Function, $INPUT:Input) </k>
      <at> 0 </at>
      <registers> nowhere </registers>
      <unique> nowhere </unique>
      <memory> nowhere </memory>
      <calls> .List </calls>
      <answers> .List </answers>
      <operations> .List </operations>
      <next> 0 </next>
      <code> .Map </code>
      <interface> .K </interface>
      <callees> .Map </callees>
      // Where the function returns to, and what it has to leave in the stack pointer and in the
      // places that keep their value.
      <back> 0p8 </back>
      <kept> .List </kept>
    </pcode>

  // Places.

  syntax Int ::= "bitsOf" "(" Varnode ")" [function, total]
  rule bitsOf(register(_, Size)) => 8 *Int Size
  rule bitsOf(unique(_, Size))   => 8 *Int Size
  rule bitsOf(ram(_, Size))      => 8 *Int Size
  rule bitsOf(const(_, Size))    => 8 *Int Size
  rule bitsOf(stack(_, Size))    => 8 *Int Size

  syntax Bits ::= "address" "(" Int ")" [function]
  rule address(N) => bits(N, addressWidth)

  // Registers, temporaries, memory, and the stack pointer.
  syntax State ::= "state" "(" Memory "," Memory "," Memory ")"

  syntax Bits ::= "value" "(" Varnode "," State ")" [function]
  rule value(const(N, Size), _)                 => bits(N, 8 *Int Size)
  rule value(register(N, Size), state(R, _, _)) => load(R, address(N), 8 *Int Size, bigEndian)
  rule value(unique(N, Size), state(_, U, _))   => load(U, address(N), 8 *Int Size, bigEndian)
  rule value(ram(N, Size), state(_, _, M))      => load(M, address(N), 8 *Int Size, bigEndian)

  syntax Write ::= Varnode "<-" Result
  syntax Result ::= Bits
  syntax KItem ::= Write
  rule <k> register(N, Size) <- V:Bits => .K ...</k>
       <registers> R => store(R, address(N), V, bigEndian) </registers>
    requires width(V) ==Int 8 *Int Size
  rule <k> unique(N, Size) <- V:Bits => .K ...</k> <unique> U => store(U, address(N), V, bigEndian) </unique>
    requires width(V) ==Int 8 *Int Size
  rule <k> ram(N, Size) <- V:Bits => .K ...</k> <memory> M => store(M, address(N), V, bigEndian) </memory>
    requires width(V) ==Int 8 *Int Size

  // From one operation to the next.

  // In a piece of code, the cell `<interface>` has its result.
  syntax KItem ::= "piece" "(" Return ")" | "end"
  rule <k> enter(Address) ~> _ => end </k> <code> Code </code> <interface> piece(_) </interface>
    requires notBool Address in_keys(Code) [priority(40)]
  rule <k> BRANCHIND(_) ~> _ => end </k>       <interface> piece(_) </interface> [priority(40)]
  rule <k> RETURN(_) ~> _ => end </k>          <interface> piece(_) </interface> [priority(40)]
  rule <k> CALL(_) ~> _ => end </k>            <interface> piece(_) </interface> [priority(40)]
  rule <k> CALLIND(_) ~> _ => end </k>         <interface> piece(_) </interface> [priority(40)]
  rule <k> CALLOTHER(_, _, _) ~> _ => end </k> <interface> piece(_) </interface> [priority(40)]
  rule <k> end => returned </k> <interface> piece(nothing) </interface>
  rule <k> end => returned(value(V, state(R, U, M))) </k>
       <interface> piece(V:Varnode) </interface>
       <registers> R </registers>
       <unique> U </unique>
       <memory> M </memory>

  syntax KItem ::= "operation" "(" Int ")"
  rule <k> enter(Address) ~> _ => operation(0) </k>
       <at> _ => Address </at>
       <code> _:Map (Address |-> instruction(Ops, Next)) </code>
       <operations> _ => Ops </operations>
       <next> _ => Next </next>
  // A jump to another function is a call, after which that function returns to our caller.
  rule <k> enter(Address) ~> _ => invoke(address(Address), Back) ~> leave </k>
       <code> Code </code>
       <callees> Callees </callees>
       <back> Back </back>
    requires notBool Address in_keys(Code) andBool isCallee(Address, Callees)
  rule <k> enter(Address) ~> _ => unspecified("what comes after a jump out of the function") </k>
       <code> Code </code>
       <callees> Callees </callees>
    requires notBool Address in_keys(Code) andBool notBool isCallee(Address, Callees)
  rule <k> operation(I) => {Ops[I]}:>Op ~> operation(I +Int 1) ...</k>
       <operations> Ops </operations>
    requires 0 <=Int I andBool I <Int size(Ops)
  rule <k> operation(I) => enter(Next) ...</k>
       <operations> Ops </operations>
       <next> Next </next>
    requires I ==Int size(Ops)
  rule <k> at(Address, O) => O ...</k> <at> _ => Address </at>

  // What an operation works out.

  rule <k> O:Compute => run(O, state(R, U, M)) ...</k>
       <registers> R </registers>
       <unique> U </unique>
       <memory> M </memory>

  syntax Write ::= "run" "(" Compute "," State ")" [function]
  rule run(INT_ADD(Out, A, B), S)         => Out <- value(A, S) +Bits value(B, S)
  rule run(INT_SUB(Out, A, B), S)         => Out <- value(A, S) -Bits value(B, S)
  rule run(INT_MULT(Out, A, B), S)        => Out <- value(A, S) *Bits value(B, S)
  rule run(INT_AND(Out, A, B), S)         => Out <- value(A, S) &Bits value(B, S)
  rule run(INT_OR(Out, A, B), S)          => Out <- value(A, S) |Bits value(B, S)
  rule run(INT_XOR(Out, A, B), S)         => Out <- value(A, S) xorBits value(B, S)
  rule run(INT_LEFT(Out, A, B), S)        => Out <- value(A, S) <<Bits value(B, S)
  rule run(INT_RIGHT(Out, A, B), S)       => Out <- value(A, S) >>lBits value(B, S)
  rule run(INT_SRIGHT(Out, A, B), S)      => Out <- value(A, S) >>aBits value(B, S)
  rule run(INT_EQUAL(Out, A, B), S)       => Out <- bool(value(A, S) ==Bits value(B, S))
  rule run(INT_NOTEQUAL(Out, A, B), S)    => Out <- bool(notBool value(A, S) ==Bits value(B, S))
  rule run(INT_LESS(Out, A, B), S)        => Out <- bool(value(A, S) <uBits value(B, S))
  rule run(INT_LESSEQUAL(Out, A, B), S)   => Out <- bool(value(A, S) <=uBits value(B, S))
  rule run(INT_SLESS(Out, A, B), S)       => Out <- bool(value(A, S) <sBits value(B, S))
  rule run(INT_SLESSEQUAL(Out, A, B), S)  => Out <- bool(value(A, S) <=sBits value(B, S))
  rule run(INT_CARRY(Out, A, B), S)       => Out <- bool(value(A, S) +Bits value(B, S) <uBits value(A, S))
  rule run(INT_SCARRY(Out, A, B), S)      => Out <- bool(addOverflows(value(A, S), value(B, S)))
  rule run(INT_SBORROW(Out, A, B), S)     => Out <- bool(subOverflows(value(A, S), value(B, S)))
  rule run(BOOL_AND(Out, A, B), S)        => Out <- value(A, S) &Bits value(B, S)
  rule run(BOOL_OR(Out, A, B), S)         => Out <- value(A, S) |Bits value(B, S)
  rule run(BOOL_XOR(Out, A, B), S)        => Out <- value(A, S) xorBits value(B, S)
  rule run(PIECE(Out, A, B), S)           => Out <- concat(value(A, S), value(B, S))
  rule run(FLOAT_ADD(Out, A, B), S)       => Out <- fadd(value(A, S), value(B, S))
  rule run(FLOAT_SUB(Out, A, B), S)       => Out <- fsub(value(A, S), value(B, S))
  rule run(FLOAT_MULT(Out, A, B), S)      => Out <- fmul(value(A, S), value(B, S))
  rule run(FLOAT_DIV(Out, A, B), S)       => Out <- fdiv(value(A, S), value(B, S))
  rule run(FLOAT_EQUAL(Out, A, B), S)     => Out <- bool(feq(value(A, S), value(B, S)))
  rule run(FLOAT_NOTEQUAL(Out, A, B), S)  => Out <- bool(notBool feq(value(A, S), value(B, S)))
  rule run(FLOAT_LESS(Out, A, B), S)      => Out <- bool(flt(value(A, S), value(B, S)))
  rule run(FLOAT_LESSEQUAL(Out, A, B), S) => Out <- bool(fle(value(A, S), value(B, S)))

  rule run(COPY(Out, A), S)        => Out <- value(A, S)
  rule run(CAST(Out, A), S)        => Out <- value(A, S)
  rule run(INT_ZEXT(Out, A), S)    => Out <- zext(value(A, S), bitsOf(Out))
  rule run(INT_SEXT(Out, A), S)    => Out <- sext(value(A, S), bitsOf(Out))
  rule run(INT_2COMP(Out, A), S)   => Out <- --Bits value(A, S)
  rule run(INT_NEGATE(Out, A), S)  => Out <- ~Bits value(A, S)
  rule run(BOOL_NEGATE(Out, A), S) => Out <- bool(value(A, S) ==Bits 0p8)
  rule run(POPCOUNT(Out, A), S)    => Out <- resize(popcount(value(A, S)), bitsOf(Out))
  rule run(LZCOUNT(Out, A), S)     => Out <- resize(lzcount(value(A, S)), bitsOf(Out))
  rule run(FLOAT_NAN(Out, A), S)   => Out <- bool(fnan(value(A, S)))
  rule run(FLOAT_NEG(Out, A), S)   => Out <- fneg(value(A, S))
  rule run(FLOAT_ABS(Out, A), S)   => Out <- fabs(value(A, S))
  rule run(FLOAT_SQRT(Out, A), S)  => Out <- fsqrt(value(A, S))
  rule run(FLOAT_CEIL(Out, A), S)  => Out <- fceil(value(A, S))
  rule run(FLOAT_FLOOR(Out, A), S) => Out <- ffloor(value(A, S))
  rule run(FLOAT_ROUND(Out, A), S) => Out <- fround(value(A, S))
  rule run(INT2FLOAT(Out, A), S)   => Out <- int2float(signed(value(A, S)), bitsOf(Out))
  rule run(FLOAT2FLOAT(Out, A), S) => Out <- float2float(value(A, S), bitsOf(Out))

  // The third operand of SUBPIECE is a constant: how many of the lowest bytes to drop.
  rule run(SUBPIECE(Out, A, const(N, _)), S)
    => Out <- resize(value(A, S) >>lBits bits(8 *Int N, 64), bitsOf(Out))
  rule run(PTRSUB(Out, A, B), S)    => Out <- value(A, S) +Bits value(B, S)
  rule run(PTRADD(Out, A, B, C), S) => Out <- value(A, S) +Bits value(B, S) *Bits value(C, S)

  // A Boolean is one byte.
  syntax Bits ::= "bool" "(" Bool ")" [function, total]
  rule bool(B) => pick(B, 1p8, 0p8)

  syntax Bits ::= "resize" "(" Bits "," Int ")" [function]
  rule resize(A, Width) => zext(A, Width)     requires width(A) <=Int Width
  rule resize(A, Width) => truncate(A, Width) requires width(A) >Int Width

  // The reference doesn't say what a division by zero gives, or the smallest number divided by -1.

  rule run(INT_DIV(Out, A, B), S)  => Out <- udiv(value(A, S), value(B, S))
  rule run(INT_REM(Out, A, B), S)  => Out <- urem(value(A, S), value(B, S))
  rule run(INT_SDIV(Out, A, B), S) => Out <- sdiv(value(A, S), value(B, S))
  rule run(INT_SREM(Out, A, B), S) => Out <- srem(value(A, S), value(B, S))

  syntax Result ::= "udiv" "(" Bits "," Bits ")"
                  | "urem" "(" Bits "," Bits ")"
                  | "sdiv" "(" Bits "," Bits ")"
                  | "srem" "(" Bits "," Bits ")"
  syntax Bool ::= "hasQuotient" "(" Bits "," Bits ")" [function]
  rule hasQuotient(A, B) => notBool B ==Bits bits(0, width(B)) andBool notBool divOverflows(A, B)

  rule <k> _ <- (udiv(A, B) => A /uBits B) ...</k> requires notBool B ==Bits bits(0, width(B))
  rule <k> _ <- (urem(A, B) => A %uBits B) ...</k> requires notBool B ==Bits bits(0, width(B))
  rule <k> _ <- (sdiv(A, B) => A /sBits B) ...</k> requires hasQuotient(A, B)
  rule <k> _ <- (srem(A, B) => A %sBits B) ...</k> requires hasQuotient(A, B)

  rule <k> _ <- udiv(_, B) => oddDivision ...</k>
    requires B ==Bits bits(0, width(B)) andBool division =/=String "zero"
  rule <k> _ <- urem(_, B) => oddDivision ...</k> requires B ==Bits bits(0, width(B))
  rule <k> _ <- sdiv(A, B) => oddDivision ...</k>
    requires notBool hasQuotient(A, B) andBool division =/=String "zero"
  rule <k> _ <- srem(A, B) => oddDivision ...</k> requires notBool hasQuotient(A, B)
  rule <k> _ <- (udiv(_, B) => B) ...</k> requires B ==Bits bits(0, width(B)) andBool division ==String "zero"
  rule <k> _ <- (sdiv(_, B) => B) ...</k> requires B ==Bits bits(0, width(B)) andBool division ==String "zero"
  rule <k> _ <- (sdiv(A, B) => A) ...</k> requires divOverflows(A, B) andBool division ==String "zero"

  syntax KItem ::= "oddDivision"
  rule <k> oddDivision ~> _ => undefined("a division that the processor refuses") </k>
    requires division ==String "traps"
  rule <k> oddDivision ~> _ => unspecified("what this processor does in such a division") </k>
    requires division =/=String "traps"

  // Nor does it say which integer a float gives that is too large for it.

  rule run(FLOAT_TRUNC(Out, A), S) => Out <- integer(value(A, S), bitsOf(Out))
  syntax Result ::= "integer" "(" Bits "," Int ")"
  rule <k> _ <- (integer(A, Width) => bits(float2int(A), Width)) ...</k> requires floatFits(A, Width)
  rule <k> _ <- (integer(A, Width) => bits(1, Width) <<Bits bits(Width -Int 1, 32)) ...</k>
    requires conversion ==String "smallest" andBool notBool floatFits(A, Width)
  rule <k> _ <- integer(A, Width) ~> _ => unspecified("which integer a float gives that doesn't fit") </k>
    requires conversion =/=String "smallest" andBool notBool floatFits(A, Width)
  syntax Bool ::= "floatFits" "(" Bits "," Int ")" [function]
  rule floatFits(A, Width) => isFinite(A) andThenBool
       (0 -Int 2 ^Int (Width -Int 1) <=Int float2int(A) andBool float2int(A) <Int 2 ^Int (Width -Int 1))

  // Memory. Other spaces than that of the program's memory aren't supported.

  rule run(LOAD(Out, "ram", A), state(R, U, M))
    => Out <- load(M, value(A, state(R, U, M)), bitsOf(Out), bigEndian)
  rule <k> STORE("ram", A, B)
        => .K ...</k>
       <registers> R </registers>
       <unique> U </unique>
       <memory> M => store(M, value(A, state(R, U, M)), value(B, state(R, U, M)), bigEndian) </memory>

  // Branches. In the space of constants, a branch goes so many operations further.

  rule <k> BRANCH(ram(Address, _)) => enter(Address) ...</k>
  rule <k> BRANCH(const(N, Size)) ~> operation(I)
        => operation(I -Int 1 +Int signed(bits(N, 8 *Int Size))) ...</k>
  rule <k> CBRANCH(To, C) => choose(value(C, state(R, U, M)) ==Bits 0p8, .K, BRANCH(To)) ...</k>
       <registers> R </registers>
       <unique> U </unique>
       <memory> M </memory>

  syntax KItem ::= "jump" "(" Bits ")" | "return" "(" Bits ")"
  rule <k> BRANCHIND(A) => jump(value(A, state(R, U, M))) ...</k>
       <registers> R </registers>
       <unique> U </unique>
       <memory> M </memory>
  rule <k> RETURN(A) => return(value(A, state(R, U, M))) ...</k>
       <registers> R </registers>
       <unique> U </unique>
       <memory> M </memory>
  rule <k> jump(To) => enter(unsigned(To)) ...</k> <code> Code </code>
    requires unsigned(To) in_keys(Code)
  rule <k> jump(To) => return(To) ...</k> <code> Code </code>
    requires notBool unsigned(To) in_keys(Code)
  rule <k> return(To) ~> _ => leave </k> <back> Back </back>          requires To ==Bits Back
  rule <k> return(To) => enter(unsigned(To)) ...</k> <back> Back </back> requires notBool To ==Bits Back

  // Interfaces.

  // What a hint says about a place. A stack slot counts from the stack pointer at the start.
  syntax Bits ::= "valueOf" "(" Varnode "," PcodeCell ")" [function, symbol(valueOf)]
  rule valueOf(V, <pcode>... <registers> R </registers> <unique> U </unique> <memory> M </memory> ...</pcode>)
    => value(V, state(R, U, M))
    requires notBool isOnStack(V)
  rule valueOf(V, <pcode>...
                    <registers> R </registers>
                    <unique> U </unique>
                    <memory> M </memory>
                    <interface> interface(_, _, _, _, Popped, _) </interface>
                    <kept> ListItem(Pointer:Bits) _ </kept>
                  ...</pcode>)
    => fetch(V, state(R, U, M), Pointer -Bits address(Popped))
    requires isOnStack(V)
  syntax Bool ::= "isOnStack" "(" Varnode ")" [function, total]
  rule isOnStack(stack(_, _)) => true
  rule isOnStack(_) => false [owise]

  // How many bits each argument has.
  syntax List ::= "parameterWidths" "(" Function ")" [function, symbol(parameterWidths)]
                | "widthsOf" "(" List ")"            [function]
  rule parameterWidths(function(_, _, interface(Parameters, _, _, _, _, _), _)) => widthsOf(Parameters)
  rule parameterWidths(block(_, _)) => .List
  rule parameterWidths(watch(F, _)) => parameterWidths(F)
  rule widthsOf(.List) => .List
  rule widthsOf(ListItem(V:Varnode) Rest) => ListItem(bitsOf(V)) widthsOf(Rest)

  // The stack pointer, and where the last of those places on the stack ends that belong to the
  // function: the address to return to, and the parameters.
  syntax List ::= "stackFrame" "(" Function "," Memory ")" [function, symbol(stackFrame)]
  syntax Int ::= "endOnStack" "(" List ")" [function]
  rule stackFrame(function(_, _, interface(Parameters, _, Place, Back, _, _), _), R)
    => ListItem(value(Place, state(R, nowhere, nowhere))) ListItem(endOnStack(ListItem(Back) Parameters))
  rule stackFrame(block(_, _), _) => .List
  rule stackFrame(watch(F, _), R) => stackFrame(F, R)
  rule endOnStack(.List) => 0
  rule endOnStack(ListItem(stack(N, Size)) Rest) => maxInt(N +Int Size, endOnStack(Rest))
  rule endOnStack(ListItem(_) Rest) => endOnStack(Rest) [owise]

  // Reads some places, given the registers, the memory and the stack pointer.
  syntax Bits ::= "fetch" "(" Varnode "," State "," Bits ")" [function]
  rule fetch(stack(N, Size), state(_, _, M), Pointer)
    => load(M, Pointer +Bits address(N), 8 *Int Size, bigEndian)
  rule fetch(V, S, _) => value(V, S) [owise]
  syntax List ::= "fetchAll" "(" List "," State "," Bits ")" [function]
  rule fetchAll(.List, _, _) => .List
  rule fetchAll(ListItem(V:Varnode) Rest, S, Pointer)
    => ListItem(fetch(V, S, Pointer)) fetchAll(Rest, S, Pointer)

  // Writes values to those of the places that are registers, or to those on the stack.
  syntax Memory ::= "toRegisters" "(" Memory "," List "," List ")" [function]
                  | "toStack" "(" Memory "," List "," List "," Bits ")" [function]
  rule toRegisters(R, .List, .List) => R
  rule toRegisters(R, ListItem(register(N, Size)) Places, ListItem(V:Bits) Values)
    => toRegisters(store(R, address(N), V, bigEndian), Places, Values)
    requires width(V) ==Int 8 *Int Size
  rule toRegisters(R, ListItem(stack(_, _)) Places, ListItem(_) Values) => toRegisters(R, Places, Values)
  rule toStack(M, .List, .List, _) => M
  rule toStack(M, ListItem(stack(N, Size)) Places, ListItem(V:Bits) Values, Pointer)
    => toStack(store(M, Pointer +Bits address(N), V, bigEndian), Places, Values, Pointer)
    requires width(V) ==Int 8 *Int Size
  rule toStack(M, ListItem(register(_, _)) Places, ListItem(_) Values, Pointer)
    => toStack(M, Places, Values, Pointer)

  syntax KItem ::= "begin" "(" Function "," Input ")" | "begin" "(" Int "," Bits ")"
  rule <k> begin(function(Start, Code, interface(Parameters, Result, Place, Back, Popped, Kept), Callees),
                 input(Arguments, M, Answers, R))
        => begin(Start, value(Place, state(R, nowhere, M))) ...</k>
       <registers> _ => toRegisters(R, Parameters, fitted(Arguments, widthsOf(Parameters))) </registers>
       <memory> _ => toStack(M, Parameters, fitted(Arguments, widthsOf(Parameters)),
                             value(Place, state(R, nowhere, M))) </memory>
       <answers> _ => Answers </answers>
       <code> _ => Code </code>
       <interface> _ => interface(Parameters, Result, Place, Back, Popped, Kept) </interface>
       <callees> _ => Callees </callees>
  rule <k> begin(block(Start, Code), input(_, M, Answers, R)) => enter(Start) ...</k>
       <registers> _ => R </registers>
       <memory> _ => M </memory>
       <answers> _ => Answers </answers>
       <code> _ => Code </code>
       <interface> _ => piece(nothing) </interface>
  rule <k> begin(watch(block(Start, Code), V), input(_, M, Answers, R)) => enter(Start) ...</k>
       <registers> _ => R </registers>
       <memory> _ => M </memory>
       <answers> _ => Answers </answers>
       <code> _ => Code </code>
       <interface> _ => piece(V) </interface>
  rule <k> begin(watch(function(Start, Code, interface(Parameters, _, Place, Back, Popped, Kept), Callees), V), I)
        => begin(function(Start, Code, interface(Parameters, V, Place, Back, Popped, Kept), Callees), I) ...</k>
  rule <k> begin(Start, Pointer) => enter(Start) ...</k>
       <registers> R </registers>
       <memory> M </memory>
       <interface> interface(_, _, _, Back, Popped, Kept) </interface>
       <back> _ => fetch(Back, state(R, nowhere, M), Pointer) </back>
       <kept> _ => ListItem(Pointer +Bits address(Popped)) fetchAll(Kept, state(R, nowhere, M), Pointer) </kept>

  syntax KItem ::= "leave"
  rule <k> leave
        => leave(ListItem(value(Place, state(R, U, M))) fetchAll(Kept, state(R, U, M), 0p8) ==K Before) ...</k>
       <registers> R </registers>
       <unique> U </unique>
       <memory> M </memory>
       <interface> interface(_, _, Place, _, _, Kept) </interface>
       <kept> Before </kept>
  syntax KItem ::= "leave" "(" Bool ")"
  rule <k> leave(true) => returned ...</k> <interface> interface(_, nothing, _, _, _, _) </interface>
  rule <k> leave(true) => returned(value(V, state(R, U, M))) ...</k>
       <interface> interface(_, V:Varnode, _, _, _, _) </interface>
       <registers> R </registers>
       <unique> U </unique>
       <memory> M </memory>
  rule <k> leave(false) => unspecified("what the caller does if its stack pointer or a register has changed") ...</k>

  // Calls. An interface for the target "any" is that of every function without one of its own.

  syntax Bool ::= "isCallee" "(" Int "," Map ")" [function]
  rule isCallee(Address, Callees) => Address in_keys(Callees) orBool "any" in_keys(Callees)
  syntax Interface ::= "callee" "(" Int "," Map ")" [function]
  rule callee(Address, Callees) => {Callees[Address]}:>Interface requires Address in_keys(Callees)
  rule callee(Address, Callees) => {Callees["any"]}:>Interface   requires notBool Address in_keys(Callees)

  rule <k> CALL(ram(Address, _)) => target(address(Address)) ...</k>
  rule <k> CALLIND(A) => target(value(A, state(R, U, M))) ...</k>
       <registers> R </registers>
       <unique> U </unique>
       <memory> M </memory>
  syntax KItem ::= "target" "(" Bits ")"
  rule <k> target(To) => invoke(To, address(Next)) ...</k> <next> Next </next> <callees> Callees </callees>
    requires isCallee(unsigned(To), Callees)
  // Some code calls the next instruction, to learn its own address.
  rule <k> target(To) => enter(unsigned(To)) ...</k> <code> Code </code> <callees> Callees </callees>
    requires notBool isCallee(unsigned(To), Callees) andBool unsigned(To) in_keys(Code)
  rule <k> target(To) ~> _ => unspecified("the interface of a function that is called") </k>
       <code> Code </code> <callees> Callees </callees>
    requires notBool isCallee(unsigned(To), Callees) andBool notBool unsigned(To) in_keys(Code)

  syntax KItem ::= "invoke" "(" Bits "," Bits ")"
                 | "invoke" "(" Bits "," Bits "," Interface "," Bits ")"
                 | "answered" "(" Interface "," Bits ")"
  rule <k> invoke(To, Back) => invoke(To, Back, callee(unsigned(To), Callees), value(Place, state(R, U, M))) ...</k>
       <callees> Callees </callees>
       <interface> interface(_, _, Place, _, _, _) </interface>
       <registers> R </registers>
       <unique> U </unique>
       <memory> M </memory>
  rule <k> invoke(To, Back, interface(Parameters, Result, Place, From, Popped, Kept), Pointer)
        => answered(interface(Parameters, Result, Place, From, Popped, Kept), Pointer) ...</k>
       <calls> ... .List => ListItem(called(To, fetchAll(Parameters, state(R, U, M), Pointer), M)) </calls>
       <registers> R </registers>
       <unique> U </unique>
       <memory> M </memory>
    requires fetch(From, state(R, U, M), Pointer) ==Bits Back
  rule <k> invoke(_, Back, interface(_, _, _, From, _, _), Pointer) ~> _
        => unspecified("where a function returns to whose return address was changed") </k>
       <registers> R </registers>
       <unique> U </unique>
       <memory> M </memory>
    requires notBool fetch(From, state(R, U, M), Pointer) ==Bits Back
  // The call leaves something in every register that it doesn't have to keep.
  rule <k> answered(interface(Parameters, Result, Place, _, Popped, Kept), Pointer) => .K ...</k>
       <answers> ListItem(answer(V, Written, Others)) => .List ... </answers>
       <registers> R
         => toRegisters(Others, ListItem(Place) Kept resultPlace(Result),
                        ListItem(Pointer +Bits address(Popped))
                          fetchAll(Kept, state(R, U, M), Pointer) resultValue(Result, V))
       </registers>
       <unique> U </unique>
       <memory> M => after(M, Written, fetchAll(Parameters, state(R, U, M), Pointer)) </memory>
  syntax List ::= "resultPlace" "(" Return ")" [function]
                | "resultValue" "(" Return "," Bits ")" [function]
  rule resultPlace(nothing) => .List
  rule resultPlace(V:Varnode) => ListItem(V)
  rule resultValue(nothing, _) => .List
  rule resultValue(Place:Varnode, V) => ListItem(lowBits(V, bitsOf(Place)))

  rule <k> CALLOTHER(_, _, _) ~> _ => unspecified("an operation that only this processor knows") </k>
endmodule
