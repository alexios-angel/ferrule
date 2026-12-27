// What the definitions have to know about the machine. `Definition.builtin` puts another text in
// the place of this one, with the values that it was asked for.

module TARGET
  imports INT
  imports BOOL
  imports STRING
  syntax Bool ::= "bigEndian" [function, total]
  rule bigEndian => false
  // The number of bits of an address.
  syntax Int ::= "addressWidth" [function, total]
  rule addressWidth => 64
  // What a division by zero and the smallest number divided by -1 do: "traps", or "zero" for a
  // processor that gives 0 and the smallest number.
  syntax String ::= "division" [function, total]
  rule division => ""
  // The language of the tree.
  syntax String ::= "language" [function, total]
  rule language => "c"
endmodule
