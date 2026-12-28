// Sums and products of two numbers with 32 bits, such as: (x + y) * 2

requires "observe.k"

module SUMS-SYNTAX
  // With INT-SYNTAX, `+1` would be a number, and `x+1` two expressions next to each other.
  imports UNSIGNED-INT-SYNTAX

  // A program that is data has the names in `symbol(…)`.
  syntax Exp ::= "x"           [symbol(x)]
               | "y"           [symbol(y)]
               | Int
               | "(" Exp ")"   [bracket]
               > Exp "*" Exp   [left, symbol(mul)]
               > Exp "+" Exp   [left, symbol(add)]
  // What somebody can write as the condition of a rewrite rule. This language has no use for it.
  syntax Conditions ::= List{Exp, ","}
endmodule

module SUMS
  imports SUMS-SYNTAX
  imports OBSERVE

  // Ferrule gives a program its input, and looks for `returned` at the end. It also compares calls and
  // memory. This language has none, and says so.
  configuration <k> run($PGM:Exp, $INPUT:Input) </k> <calls> .List </calls> <memory> nowhere </memory>
  syntax KItem ::= run(Exp, Input)
  rule run(E, input(ListItem(X) ListItem(Y), _, _, _)) => returned(value(E, X, Y))

  syntax Bits ::= value(Exp, Bits, Bits) [function]
  rule value(x, X, _) => X
  rule value(y, _, Y) => Y
  rule value(N:Int, _, _) => bits(N, 32)
  rule value(A * B, X, Y) => value(A, X, Y) *Bits value(B, X, Y)
  rule value(A + B, X, Y) => value(A, X, Y) +Bits value(B, X, Y)

  // For questions about every input: how many bits each argument has.
  syntax List ::= parameterWidths(Exp) [function, symbol(parameterWidths)]
  rule parameterWidths(_) => ListItem(32) ListItem(32)

  // For `check_rule`: pairs of programs, with the types that they are for. One pair is enough here.
  syntax RuleCase ::= ruleCase(Exp, Exp, Map)
  syntax List ::= ruleCases(Exp, Exp, Conditions) [function, symbol(ruleCases)]
  rule ruleCases(Before, After, _) => ListItem(ruleCase(Before, After, .Map))
endmodule
