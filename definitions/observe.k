// What a comparison of two programs looks at. A language works with `equivalent` once its
// definition uses this module, which means:
//
// - It gets the program as `$PGM` and an `Input` as `$INPUT`.
// - It ends with one of the terms of the sort `End` alone in the cell `<k>`.
// - The cell `<memory>` has the memory that a caller can see.
// - The cell `<calls>` has a `called(…)` for each call, the first one first. What a call gives comes from
//   the front of the cell `<answers>`.
// - The function `parameterWidths` gives a list with the number of bits of each argument of a program.
// - The cell `<at>` says which place in the source is running.

requires "target.k"

module OBSERVE
  imports MEMORY
  imports STRING
  imports LIST
  imports FLOAT-BITS
  imports TARGET

  // The arguments, the memory, what each call gives, and the registers. A language without registers
  // has no use for the last one.
  syntax Input ::= "input" "(" List "," Memory "," List "," Memory ")" [symbol(input)]

  // The result of a call, the bytes that it writes by their address, and what it leaves in the
  // registers.
  syntax Answer ::= "answer" "(" Bits "," Map "," Memory ")" [symbol(answer)]

  // The target of a call, its arguments, and the memory that it can see.
  syntax Call ::= "called" "(" KItem "," List "," Memory ")" [symbol(called)]

  syntax End ::= "returned" "(" Bits ")"      [symbol(returned)]
               | "returned"                   [symbol(returnedNothing)]
               // Whatever happens now, nobody may rely on it. An optimiser can turn it into
               // anything, so code that gets here must come from code that got here as well.
               | "undefined" "(" String ")"   [symbol(undefined)]
               // The language or the processor allows several things, or doesn't say which.
               | "unspecified" "(" String ")" [symbol(unspecified)]

  // Goes on with one of two things.
  syntax KItem ::= "choose" "(" Bool "," K "," K ")"
  rule <k> choose(true, Then, _) => Then ...</k>
  rule <k> choose(false, _, Else) => Else ...</k>

  // Memory in which every byte is 0, except for those that are given by their address.
  syntax Memory ::= "zeros" "(" Map ")" [function, symbol(zeros)]
  rule zeros(Bytes) => putAll(memory(filled(0p8), .Map), Bytes)

  // Memory from which nothing can be read before it was written.
  syntax Memory ::= "nowhere"         [function]
                  | "nothingWritten" [symbol(nothingWritten)]
  rule nowhere => memory(nothingWritten, .Map)

  syntax Memory ::= "putAll" "(" Memory "," Map ")" [function]
                  | "putEach" "(" Memory "," Map "," List ")" [function]
  rule putAll(M, Bytes) => putEach(M, Bytes, keys_list(Bytes))
  rule putEach(M, _, .List) => M
  rule putEach(M, Bytes, ListItem(Address:Int) Rest)
    => putEach(put(M, bits(Address, addressWidth), {Bytes[Address]}:>Bytes), Bytes, Rest)

  // The sum, difference or product of two signed numbers has one value more than fits.
  syntax Bool ::= "addOverflows" "(" Bits "," Bits ")" [function]
                | "subOverflows" "(" Bits "," Bits ")" [function]
                | "mulOverflows" "(" Bits "," Bits ")" [function]
                | "divOverflows" "(" Bits "," Bits ")" [function]
  rule addOverflows(A, B) => notBool
       sext(A, width(A) +Int 1) +Bits sext(B, width(A) +Int 1) ==Bits sext(A +Bits B, width(A) +Int 1)
  rule subOverflows(A, B) => notBool
       sext(A, width(A) +Int 1) -Bits sext(B, width(A) +Int 1) ==Bits sext(A -Bits B, width(A) +Int 1)
  rule mulOverflows(A, B) => notBool
       sext(A, 2 *Int width(A)) *Bits sext(B, 2 *Int width(A)) ==Bits sext(A *Bits B, 2 *Int width(A))
  rule divOverflows(A, B) => A ==Bits smallest(width(A)) andBool B ==Bits bits(-1, width(A))

  syntax Bool ::= "isFinite" "(" Bits ")" [function]
  rule isFinite(A) => feq(fsub(A, A), fsub(A, A))

  syntax Bits ::= "smallest" "(" Int ")" [function]
  rule smallest(Width) => bits(1, Width) <<Bits bits(Width -Int 1, 32)
endmodule
