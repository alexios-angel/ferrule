// What differs between the languages of the tree. The sources are the C17 and C++20 standards, the
// Rust reference, the Java 21 language specification and ECMAScript 2024.
//
// `c-wrapv` is C as gcc compiles it with -fwrapv: signed numbers wrap. If a question never comes up in a
// language, its answer is empty.

requires "target.k"

module LANGUAGES
  imports TARGET

  syntax Row ::= "row" "(" String "," String "," String "," String "," String "," String ")"
  syntax Row ::= "table" "(" Question ")" [function]
  syntax Question ::= "signedOverflow" | "unsignedOverflow" | "oversizedShift" | "leftShiftOfSign"
                    | "smallestByMinusOne" | "floatTooLarge" | "narrowOperands" | "comparisonGives"
                    | "implicitConversion" | "orderOfOperands" | "orderOfAssignment" | "pointers"
                    | "unsignedShift" | "wrappingOperators" | "unsignedTypes" | "booleanToNumber"
                    | "booleansInOrder" | "negativeUnsigned" | "notInverts"

  //                                     c            c-wrapv      cpp          rust         java         javascript
  rule table(signedOverflow)     => row("undefined", "wraps",     "undefined", "undefined", "wraps",     "")
  rule table(unsignedOverflow)   => row("wraps",     "wraps",     "wraps",     "undefined", "wraps",     "")
  // By as many bits as the number has, or by more.
  rule table(oversizedShift)     => row("undefined", "undefined", "undefined", "undefined", "masked",    "masked")
  // To the left, if the number is negative or its sign changes.
  rule table(leftShiftOfSign)    => row("undefined", "wraps",     "wraps",     "wraps",     "wraps",     "wraps")
  rule table(smallestByMinusOne) => row("undefined", "undefined", "undefined", "undefined", "wraps",     "")
  // A conversion to an integer that can't hold the number. Java takes the nearest int first, and then
  // its lowest bits for a narrower type.
  rule table(floatTooLarge)      => row("undefined", "undefined", "undefined", "nearest",   "nearest int", "")
  // Numbers of 8 and 16 bits, and operands of two types. JavaScript has one type for all of them.
  rule table(narrowOperands)     => row("to int",    "to int",    "to int",    "refused",   "to int",    "number")
  rule table(comparisonGives)    => row("int",       "int",       "bool",      "bool",      "bool",      "bool")
  rule table(implicitConversion) => row("any",       "any",       "any",       "none",      "wider",     "")
  rule table(orderOfOperands)    => row("any",       "any",       "any",       "left",      "left",      "left")
  // Which side comes first.
  rule table(orderOfAssignment)  => row("any",       "any",       "right",     "right",     "left",      "left")
  rule table(pointers)           => row("yes",       "yes",       "yes",       "yes",       "no",        "no")
  // `>>>`
  rule table(unsignedShift)      => row("no",        "no",        "no",        "no",        "yes",       "yes")
  // `+%`, `-%` and `*%`, which stand for `wrapping_add` and the others.
  rule table(wrappingOperators)  => row("no",        "no",        "no",        "yes",       "no",        "no")
  // Java's only one is `char`, which has 16 bits.
  rule table(unsignedTypes)      => row("all",       "all",       "all",       "all",       "char",      "all")
  // By a cast, if by nothing else.
  rule table(booleanToNumber)    => row("yes",       "yes",       "yes",       "yes",       "no",        "yes")
  // Whether one can be less than another.
  rule table(booleansInOrder)    => row("yes",       "yes",       "yes",       "yes",       "no",        "yes")
  // `-` in front of an unsigned number.
  rule table(negativeUnsigned)   => row("yes",       "yes",       "yes",       "no",        "yes",       "yes")
  // `!` in front of a number turns its bits around, as `~` does elsewhere.
  rule table(notInverts)         => row("no",        "no",        "no",        "yes",       "no",        "no")

  syntax String ::= "says" "(" Question ")" [function]
                  | "column" "(" String "," Row ")" [function]
  rule says(Q) => column(language, table(Q))
  rule column("c",          row(S, _, _, _, _, _)) => S
  rule column("c-wrapv",    row(_, S, _, _, _, _)) => S
  rule column("cpp",        row(_, _, S, _, _, _)) => S
  rule column("rust",       row(_, _, _, S, _, _)) => S
  rule column("java",       row(_, _, _, _, S, _)) => S
  rule column("javascript", row(_, _, _, _, _, S)) => S
endmodule
