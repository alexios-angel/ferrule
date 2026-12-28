// What a comparison of two programs looks at. A language works with `equivalent` once its
// definition uses this module, which means:
//
// - It gets the program as `$PGM` and an `Input` as `$INPUT`.
// - It ends with one of the terms of the sort `End` alone in the cell `<k>`.
// - The cell `<memory>` has the memory that a caller can see. In a language without memory it has
//   `nowhere`.
// - The cell `<calls>` has a `called(…)` for each call, the first one first. What a call gives comes from
//   the front of the cell `<answers>`. In a language without calls, `<calls>` has `.List`.
// - The function `parameterWidths` gives a list with the number of bits of each argument of a program.
//   An argument can have more bits than that, and then only the lowest ones count.
// - A language in which a function has a stack frame of its own has a function `stackFrame`. From a
//   program and its registers it gives a list with the stack pointer at the start, and how many
//   bytes from there on belong to the function as well. It is empty for a piece of code.
// - The cell `<at>` says which place in the source is running.
// - `enter(Place)` comes first in the cell `<k>` whenever the program gets to a place where a hint can
//   say that two programs meet, such as the start of each round of a loop. The next step puts the
//   place into `<at>`, and everything that the program goes on with is in the configuration then.
// - The function `valueOf` says for such hints what a variable, a register or a stack slot has. It
//   takes the name and the cell around all others.
// - For `check_rule`, the function `ruleCases` takes the code before, the code after and the
//   conditions, and gives a list of pairs of programs with the types that they are for. In those a hole
//   calls a function. `ruleInput` says for an input what the holes and the variables have. All three are
//   read like programs, so their syntax has to be in the module with the syntax of programs.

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

  // The result of a call, of which only as many bits count as the result has, what it writes, and
  // what it leaves in the registers.
  syntax Answer ::= "answer" "(" Bits "," Written "," Memory ")" [symbol(answer)]
  // Some bytes by their address, or everything that the memory has after the call.
  syntax Written ::= Map | Memory

  // The target of a call, its arguments, and the memory that it can see.
  syntax Call ::= "called" "(" KItem "," List "," Memory ")" [symbol(called)]

  syntax End ::= "returned" "(" Bits ")"      [symbol(returned)]
               | "returned"                   [symbol(returnedNothing)]
               // Whatever happens now, nobody may rely on it. An optimiser can turn it into
               // anything, so code that gets here must come from code that got here as well.
               | "undefined" "(" String ")"   [symbol(undefined)]
               // The language has no such program, for example because the types don't fit.
               | "refused" "(" String ")"     [symbol(refused)]
               // The language or the processor allows several things, or doesn't say which.
               | "unspecified" "(" String ")" [symbol(unspecified)]

  syntax KItem ::= "enter" "(" Int ")" [symbol(enter)]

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

  // The memory after a call with these arguments.
  syntax Memory ::= "after" "(" Memory "," Written "," List ")" [function]
                  | "exchanged" "(" Memory "," Memory "," List ")" [function, hook(MEMORY.exchange)]
  rule after(M, Bytes:Map, _) => putAll(M, Bytes)
  rule after(M, New:Memory, Arguments) => exchanged(M, New, Arguments)

  // The lowest bits of values that can have more of them than are used.
  syntax Bits ::= "lowBits" "(" Bits "," Int ")" [function]
  rule lowBits(B, Width) => B requires width(B) ==Int Width
  rule lowBits(B, Width) => truncate(B, Width) requires width(B) >Int Width
  syntax List ::= "fitted" "(" List "," List ")" [function]
  rule fitted(_, .List) => .List
  rule fitted(ListItem(B:Bits) Bs, ListItem(Width:Int) Widths) => ListItem(lowBits(B, Width)) fitted(Bs, Widths)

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

  syntax Bits ::= "smallest" "(" Int ")" [function]
  rule smallest(Width) => bits(1, Width) <<Bits bits(Width -Int 1, 32)
endmodule
