// A small syntax tree for C, C++, Rust, Java and JavaScript. `languages.k` has what differs between
// them, and `target.k` says which one it is.
//
// The syntax looks like C in all of them. Types have their size in their name. JavaScript has only
// numbers and Booleans, so its parameters and its result have a type, and nothing else needs one.
// Structures, arrays, `switch`, `goto` and the address of a variable aren't there: write a field as
// `*(int32*) (p + 8)`.

requires "observe.k"
requires "languages.k"

module TREE-SYNTAX
  imports INT-SYNTAX
  imports BOOL-SYNTAX
  imports ID-SYNTAX
  imports BITS

  syntax Named ::= "int8"   [symbol(int8)]
                | "int16"   [symbol(int16)]
                | "int32"   [symbol(int32)]
                | "int64"   [symbol(int64)]
                | "uint8"   [symbol(uint8)]
                | "uint16"  [symbol(uint16)]
                | "uint32"  [symbol(uint32)]
                | "uint64"  [symbol(uint64)]
                | "bool"    [symbol(bool)]
                | "float32" [symbol(float32)]
                | "float64" [symbol(float64)]
  syntax Type ::= Named
                | "void"    [symbol(void)]
                // The type of the first value.
                | "var"     [symbol(var)]
                | Type "*"  [symbol(pointer)]

  syntax Exp ::= Int
               | Bool
               | Id
               | "float" "(" Bits ")"            [symbol(float)]
               | "(" Exp ")"                     [bracket]
               > Id "(" Exps ")"                 [symbol(call)]
               // The type of the result, the address, and the arguments with their types.
               | "indirect" "<" Type ">" "(" Exp ")" "(" Exps ")" [symbol(callPointer)]
               | Exp "[" Exp "]"                 [symbol(index)]
               | Exp "++"                        [symbol(postIncrement)]
               | Exp "--"                        [symbol(postDecrement)]
               > "-" Exp                         [symbol(neg)]
               | "~" Exp                         [symbol(inv)]
               | "!" Exp                         [symbol(not)]
               | "*" Exp                         [symbol(deref)]
               | "++" Exp                        [symbol(preIncrement)]
               | "--" Exp                        [symbol(preDecrement)]
               | "(" Type ")" Exp                [symbol(cast)]
               > left:
                 Exp "*" Exp                     [symbol(mul)]
               | Exp "/" Exp                     [symbol(div)]
               | Exp "%" Exp                     [symbol(rem)]
               | Exp "*%" Exp                    [symbol(wrappingMul)]
               > left:
                 Exp "+" Exp                     [symbol(add)]
               | Exp "-" Exp                     [symbol(sub)]
               | Exp "+%" Exp                    [symbol(wrappingAdd)]
               | Exp "-%" Exp                    [symbol(wrappingSub)]
               > left:
                 Exp "<<" Exp                    [symbol(shl)]
               | Exp ">>" Exp                    [symbol(shr)]
               | Exp ">>>" Exp                   [symbol(ushr)]
               > left:
                 Exp "<" Exp                     [symbol(lt)]
               | Exp "<=" Exp                    [symbol(le)]
               | Exp ">" Exp                     [symbol(gt)]
               | Exp ">=" Exp                    [symbol(ge)]
               > left:
                 Exp "==" Exp                    [symbol(eq)]
               | Exp "!=" Exp                    [symbol(ne)]
               > left: Exp "&" Exp               [symbol(band)]
               > left: Exp "^" Exp               [symbol(bxor)]
               > left: Exp "|" Exp               [symbol(bor)]
               > left: Exp "&&" Exp              [symbol(land)]
               > left: Exp "||" Exp              [symbol(lor)]
               > right:
                 Exp "?" Exp ":" Exp             [symbol(cond)]
               | Exp "=" Exp                     [symbol(assign)]
               | Exp Update Exp                  [symbol(update)]
  // Any expression, in a rewrite rule. Without a type it stands for one of any number type.
  syntax Exp ::= Id ":" "Exp"                    [symbol(untypedHole)]
               | Id ":" Named                    [symbol(typedHole)]
               | Id ":" "(" Type ")"             [symbol(pointerHole)]
  syntax Exps ::= List{Exp, ","}                 [symbol(exps)]
  syntax Update ::= "+=" [symbol(addTo)]
                  | "-=" [symbol(subFrom)]
                  | "*=" [symbol(mulBy)]
                  | "/=" [symbol(divBy)]
                  | "%=" [symbol(remBy)]
                  | "<<=" [symbol(shlBy)]
                  | ">>=" [symbol(shrBy)]
                  | ">>>=" [symbol(ushrBy)]
                  | "&=" [symbol(bandWith)]
                  | "|=" [symbol(borWith)]
                  | "^=" [symbol(bxorWith)]

  syntax Stmt ::= Exp ";"                                     [symbol(exp)]
                | Type Id "=" Exp ";"                         [symbol(declare)]
                | Type Id ";"                                 [symbol(declareOnly)]
                | "if" "(" Exp ")" Stmt "else" Stmt           [symbol(ifElse), prefer]
                | "if" "(" Exp ")" Stmt                       [symbol(if)]
                | "while" "(" Exp ")" Stmt                    [symbol(while)]
                | "do" Stmt "while" "(" Exp ")" ";"           [symbol(doWhile)]
                | "for" "(" Stmt Exp ";" Exp ")" Stmt         [symbol(for)]
                | "return" Exp ";"                            [symbol(return)]
                | "return" ";"                                [symbol(returnNothing)]
                | "break" ";"                                 [symbol(break)]
                | "continue" ";"                              [symbol(continue)]
                | ";"                                         [symbol(empty)]
                | Block
                // Any statement, in a rewrite rule.
                | Id ":" "Stmt"                               [symbol(statementHole)]
                // Where a statement comes from, such as a line.
                | "@" Int Stmt                                [symbol(at)]
  syntax Block ::= "{" Stmts "}"                              [symbol(block)]
  syntax Stmts ::= List{Stmt, ""}                             [symbol(stmts)]

  syntax Param ::= Type Id                                    [symbol(param)]
  syntax Params ::= List{Param, ","}                          [symbol(params)]
  syntax Types ::= List{Type, ","}                            [symbol(types)]
  // A function that is called: its address, its result, its name and its parameters.
  syntax Extern ::= "extern" Int Type Id "(" Types ")" ";"    [symbol(extern)]
  syntax Externs ::= List{Extern, ""}                         [symbol(externs)]
  syntax Function ::= Externs Type Id "(" Params ")" Block    [symbol(function)]
  // One side of a rewrite rule.
  syntax Code ::= Exp | Stmts
endmodule

module TREE-VALUES
  imports TREE-SYNTAX
  imports LANGUAGES
  imports OBSERVE
  imports BOOL
  imports K-EQUAL

  // An integer from the source stays without a type until something needs one.
  syntax Value ::= Int | "val" "(" Bits "," Type ")" [symbol(val)]
  syntax Outcome ::= Value | End

  syntax Outcome ::= "defined" "(" Bool "," Outcome "," String ")" [function]
  rule defined(true, V, _)       => V
  rule defined(false, _, Reason) => undefined(Reason)

  // Types.

  syntax Int ::= "bitsOf" "(" Type ")" [function]
  rule bitsOf(int8)    => 8
  rule bitsOf(int16)   => 16
  rule bitsOf(int32)   => 32
  rule bitsOf(int64)   => 64
  rule bitsOf(uint8)   => 8
  rule bitsOf(uint16)  => 16
  rule bitsOf(uint32)  => 32
  rule bitsOf(uint64)  => 64
  rule bitsOf(bool)    => 8
  rule bitsOf(float32) => 32
  rule bitsOf(float64) => 64
  rule bitsOf(_ *)     => addressWidth

  // "signed", "unsigned", "float", "bool", "pointer" or "".
  syntax String ::= "kind" "(" Type ")" [function, total]
  rule kind(int8)    => "signed"
  rule kind(int16)   => "signed"
  rule kind(int32)   => "signed"
  rule kind(int64)   => "signed"
  rule kind(uint8)   => "unsigned"
  rule kind(uint16)  => "unsigned"
  rule kind(uint32)  => "unsigned"
  rule kind(uint64)  => "unsigned"
  rule kind(float32) => "float"
  rule kind(float64) => "float"
  rule kind(bool)    => "bool"
  rule kind(_ *)     => "pointer"
  rule kind(_)       => "" [owise]

  syntax Bool ::= "isInteger" "(" Type ")" [function, total]
                | "isNumber" "(" Type ")"  [function, total]
                | "isKnown" "(" Type ")"   [function, total]
  rule isInteger(T) => kind(T) ==String "signed" orBool kind(T) ==String "unsigned"
  rule isNumber(T) => isInteger(T) orBool kind(T) ==String "float"
  // Java's `char` is the only unsigned type there.
  rule isKnown(uint8)  => language =/=String "java"
  rule isKnown(uint32) => language =/=String "java"
  rule isKnown(uint64) => language =/=String "java"
  rule isKnown(_ *)    => says(pointers) ==String "yes"
  rule isKnown(_)      => true [owise]

  syntax Type ::= "typeOf" "(" Value ")" [function, total]
  rule typeOf(val(_, T)) => T
  rule typeOf(I:Int) => int32 requires 0 -Int 2 ^Int 31 <Int I andBool I <Int 2 ^Int 31
  // In C, -2147483648 is a long, because 2147483648 is one.
  rule typeOf(-2147483648) => int32 requires says(implicitConversion) =/=String "any"
  rule typeOf(_:Int) => int64 [owise]

  // The type in which two operands meet, or `void` if there is none.
  syntax Type ::= "promoted" "(" Type ")"         [function, total]
                | "common" "(" Type "," Type ")"  [function, total]
                | "usual" "(" Type "," Type ")"   [function, total]
                | "comparison"                    [function]
  rule promoted(T) => int32
    requires says(narrowOperands) ==String "to int"
     andBool ((isInteger(T) andThenBool bitsOf(T) <Int 32)
              orBool (kind(T) ==String "bool" andBool language =/=String "java"))
  rule promoted(T) => T [owise]
  rule common(T, T) => promoted(T)
  rule common(T, U) => usual(promoted(T), promoted(U))
    requires T =/=K U andBool says(narrowOperands) ==String "to int"
     andBool isNumber(promoted(T)) andBool isNumber(promoted(U))
  rule common(_, _) => void [owise]
  rule usual(T, T) => T
  rule usual(float64, _) => float64
  rule usual(_, float64) => float64
  rule usual(float32, T) => float32 requires T =/=K float64
  rule usual(T, float32) => float32 requires T =/=K float64
  rule usual(uint64, T) => uint64 requires isInteger(T)
  rule usual(T, uint64) => uint64 requires isInteger(T)
  rule usual(int64, T) => int64 requires isInteger(T) andBool T =/=K uint64
  rule usual(T, int64) => int64 requires isInteger(T) andBool T =/=K uint64
  rule usual(uint32, int32) => uint32
  rule usual(int32, uint32) => uint32
  rule usual(_, _) => void [owise]
  rule comparison => int32 requires says(comparisonGives) ==String "int"
  rule comparison => bool  requires says(comparisonGives) ==String "bool"

  // The type in which two values meet. A plain number takes the type of the other operand if
  // nothing else could make them meet.
  syntax Type ::= "meeting" "(" Value "," Value ")" [function, total]
  rule meeting(val(_, T), I:Int) => T
    requires says(narrowOperands) ==String "refused" andBool isInteger(T) andBool fits(I, T)
  rule meeting(I:Int, val(_, T)) => T
    requires says(narrowOperands) ==String "refused" andBool isInteger(T) andBool fits(I, T)
  rule meeting(A, B) => common(typeOf(A), typeOf(B)) [owise]

  syntax Bool ::= "fits" "(" Int "," Type ")" [function]
  rule fits(I, T) => 0 -Int 2 ^Int (bitsOf(T) -Int 1) <=Int I andBool I <Int 2 ^Int (bitsOf(T) -Int 1)
    requires kind(T) ==String "signed"
  rule fits(I, T) => 0 <=Int I andBool I <Int 2 ^Int bitsOf(T)
    requires kind(T) ==String "unsigned"

  // Conversions.

  syntax Bits ::= "bit" "(" Bool ")" [function, total]
  rule bit(B) => pick(B, 1p8, 0p8)
  syntax Bits ::= "extend" "(" Bits "," Type "," Int ")" [function]
  rule extend(B, _, Width) => truncate(B, Width) requires Width <=Int width(B)
  rule extend(B, T, Width) => sext(B, Width) requires Width >Int width(B) andBool kind(T) ==String "signed"
  rule extend(B, T, Width) => zext(B, Width) requires Width >Int width(B) andBool kind(T) =/=String "signed"
  syntax Int ::= "number" "(" Bits "," Type ")" [function]
  rule number(B, T) => signed(B)   requires kind(T) ==String "signed"
  rule number(B, T) => unsigned(B) requires kind(T) =/=String "signed"

  // A conversion that always works: from an integer or a Boolean to a number, or from a float to a
  // float.
  syntax Bits ::= "to" "(" Type "," Value ")" [function]
  rule to(T, I:Int) => bits(I, bitsOf(T))              requires isInteger(T)
  rule to(T, I:Int) => int2float(I, bitsOf(T))         requires kind(T) ==String "float"
  rule to(T, val(B, T)) => B
  rule to(T, val(B, U)) => extend(B, U, bitsOf(T))     requires T =/=K U andBool isInteger(T)
  rule to(T, val(B, U)) => float2float(B, bitsOf(T))
    requires T =/=K U andBool kind(T) ==String "float" andBool kind(U) ==String "float"
  rule to(T, val(B, U)) => int2float(number(B, U), bitsOf(T))
    requires kind(T) ==String "float" andBool kind(U) =/=String "float"

  // The conversion that a cast asks for.
  syntax Outcome ::= "convert" "(" Value "," Type ")" [function, symbol(convert)]
                   | "toInteger" "(" Bits "," Type ")" [function]
                   | "noConversion"                  [function]
  rule noConversion => refused("a conversion that " +String language +String " doesn't have")
  rule convert(val(B, T), T) => val(B, T)
  rule convert(I:Int, T) => val(to(T, I), T) requires isKnown(T) andBool isNumber(T)
  rule convert(I:Int, T) => convert(val(bits(I, 64), int64), T)
    requires isKnown(T) andBool notBool isNumber(T)
  rule convert(val(B, U), T) => val(to(T, val(B, U)), T)
    requires T =/=K U andBool isKnown(T) andBool isNumber(T)
     andBool (isInteger(U) orBool (kind(U) ==String "bool" andBool canBeNumber))
  rule convert(val(B, U), T) => val(to(T, val(B, U)), T)
    requires T =/=K U andBool isKnown(T) andBool kind(U) ==String "float" andBool kind(T) ==String "float"
  rule convert(val(B, U), T) => toInteger(B, T)
    requires isKnown(T) andBool kind(U) ==String "float" andBool isInteger(T)
  rule convert(val(B, U), bool) => val(bit(isTrue(val(B, U))), bool)
    requires U =/=K bool andBool says(implicitConversion) ==String "any"
  rule convert(val(B, U), T *) => val(extend(B, U, addressWidth), T *)
    requires T * =/=K U andBool isKnown(T *) andBool (isInteger(U) orBool kind(U) ==String "pointer")
  rule convert(val(B, _ *), T) => val(extend(B, void, bitsOf(T)), T)
    requires isInteger(T)
  rule convert(_, _) => noConversion [owise]
  // A Boolean can be cast to a number, but not in Java.
  syntax Bool ::= "canBeNumber" [function]
  rule canBeNumber => language =/=String "java"

  rule toInteger(B, T) => val(bits(float2int(B), bitsOf(T)), T)
    requires isFinite(B) andThenBool fits(float2int(B), T)
  rule toInteger(B, T) => tooLarge(B, T) requires notBool (isFinite(B) andThenBool fits(float2int(B), T))
  syntax Outcome ::= "tooLarge" "(" Bits "," Type ")" [function]
  rule tooLarge(_, _) => undefined("a conversion of a float to an integer that can't hold it")
    requires says(floatTooLarge) ==String "undefined"
  // Java goes through int to the narrower types.
  rule tooLarge(B, T) => val(truncate(nearest(B, int32), bitsOf(T)), T)
    requires says(floatTooLarge) ==String "nearest" andBool language ==String "java" andBool bitsOf(T) <Int 32
  rule tooLarge(B, T) => val(nearest(B, T), T)
    requires says(floatTooLarge) ==String "nearest" andBool (language =/=String "java" orBool 32 <=Int bitsOf(T))
  syntax Bits ::= "nearest" "(" Bits "," Type ")" [function]
  rule nearest(B, T) => bits(0, bitsOf(T)) requires fnan(B)
  rule nearest(B, T) => bits(float2int(B), bitsOf(T)) requires isFinite(B) andThenBool fits(float2int(B), T)
  rule nearest(B, T) => #if flt(B, int2float(0, width(B))) #then lowest(T) #else highest(T) #fi
    requires notBool fnan(B) andBool notBool (isFinite(B) andThenBool fits(float2int(B), T))
  syntax Bits ::= "lowest" "(" Type ")"  [function]
                | "highest" "(" Type ")" [function]
  rule lowest(T) => smallest(bitsOf(T))   requires kind(T) ==String "signed"
  rule lowest(T) => bits(0, bitsOf(T))    requires kind(T) ==String "unsigned"
  rule highest(T) => ~Bits lowest(T)

  // The conversion that comes with an assignment, an argument or a result.
  syntax Outcome ::= "implicit" "(" Value "," Type ")" [function]
  rule implicit(V, var) => convert(V, typeOf(V))
  rule implicit(V, T) => V requires language ==String "javascript" andBool T =/=K var
  rule implicit(V, T) => convert(V, T)
    requires T =/=K var andBool language =/=String "javascript" andBool allowed(V, T)
  rule implicit(V, T) => noConversion
    requires T =/=K var andBool language =/=String "javascript" andBool notBool allowed(V, T)
  syntax Bool ::= "allowed" "(" Value "," Type ")" [function]
  rule allowed(val(_, T), T) => true
  rule allowed(I:Int, T) => true
    requires says(implicitConversion) =/=String "any" andBool (isInteger(T) andThenBool fits(I, T))
  rule allowed(V, T) => true
    requires typeOf(V) =/=K T andBool says(implicitConversion) ==String "wider" andBool isNumber(T)
     andBool isWider(typeOf(V), T)
  rule allowed(_, _) => says(implicitConversion) ==String "any" [owise]
  // From one Java type to another without a cast.
  syntax Bool ::= "isWider" "(" Type "," Type ")" [function, total]
  rule isWider(T, U)
    => kind(T) ==String "signed" andBool kind(U) ==String "signed" andBool bitsOf(T) <Int bitsOf(U)
    requires kind(U) =/=String "float" andBool T =/=K uint16
  rule isWider(uint16, U) => U ==K int32 orBool U ==K int64 requires kind(U) =/=String "float"
  rule isWider(T, U) => isInteger(T) orBool (T ==K float32 andBool U ==K float64)
    requires kind(U) ==String "float"

  // Conditions.

  syntax Bool ::= "isTrue" "(" Value ")"      [function]
                | "isCondition" "(" Value ")" [function]
  rule isTrue(I:Int) => I =/=Int 0
  rule isTrue(val(B, T)) => notBool B ==Bits bits(0, width(B)) requires kind(T) =/=String "float"
  rule isTrue(val(B, T)) => notBool feq(B, int2float(0, width(B)))
    requires kind(T) ==String "float" andBool language =/=String "javascript"
  rule isTrue(val(B, T)) => notBool (feq(B, int2float(0, width(B))) orBool fnan(B))
    requires kind(T) ==String "float" andBool language ==String "javascript"
  rule isCondition(V)
    => typeOf(V) ==K bool orBool says(implicitConversion) ==String "any" orBool language ==String "javascript"

  syntax Value ::= "truth" "(" Bool ")" [function]
  rule truth(B) => val(extend(bit(B), bool, bitsOf(comparison)), comparison)

  // Operators.

  syntax Operator ::= "plus"          [symbol(plus)]
                    | "minus"         [symbol(minus)]
                    | "times"         [symbol(times)]
                    | "over"          [symbol(over)]
                    | "modulo"        [symbol(modulo)]
                    | "left"          [symbol(left)]
                    | "right"         [symbol(right)]
                    | "rightUnsigned" [symbol(rightUnsigned)]
                    | "less"          [symbol(less)]
                    | "lessEqual"     [symbol(lessEqual)]
                    | "greater"       [symbol(greater)]
                    | "greaterEqual"  [symbol(greaterEqual)]
                    | "equal"         [symbol(equal)]
                    | "notEqual"      [symbol(notEqual)]
                    | "and"           [symbol(and)]
                    | "xor"           [symbol(xor)]
                    | "or"            [symbol(or)]
                    | "plusWrapping"  [symbol(plusWrapping)]
                    | "minusWrapping" [symbol(minusWrapping)]
                    | "timesWrapping" [symbol(timesWrapping)]

  // "arithmetic", "wrapping", "division", "bits", "shift" or "comparison".
  syntax String ::= "group" "(" Operator ")" [function, total]
  rule group(plus)          => "arithmetic"
  rule group(minus)         => "arithmetic"
  rule group(times)         => "arithmetic"
  rule group(plusWrapping)  => "wrapping"
  rule group(minusWrapping) => "wrapping"
  rule group(timesWrapping) => "wrapping"
  rule group(over)          => "division"
  rule group(modulo)        => "division"
  rule group(and)           => "bits"
  rule group(xor)           => "bits"
  rule group(or)            => "bits"
  rule group(left)          => "shift"
  rule group(right)         => "shift"
  rule group(rightUnsigned) => "shift"
  rule group(_)             => "comparison" [owise]

  // The type of a result, or `void` if the language doesn't have the operator for these types.
  syntax Type ::= "resultType" "(" Operator "," Type "," Type ")" [function, total]
  rule resultType(O, T, U) => comparison requires group(O) ==String "comparison"
  rule resultType(O, T, _) => promoted(T) requires group(O) ==String "shift"
  rule resultType(O, T *, U) => T * requires (O ==K plus orBool O ==K minus) andBool isInteger(U)
  rule resultType(plus, T, U *) => U * requires isInteger(T)
  rule resultType(minus, T *, T *) => int64
  rule resultType(O, T, U) => common(T, U) [owise]

  syntax Outcome ::= "apply" "(" Operator "," Value "," Value ")" [function, symbol(apply)]
                   | "noOperator" [function]
  rule noOperator => refused("an operator that " +String language +String " doesn't have for these types")
  rule apply(O, A, B) => noOperator
    requires (group(O) ==String "wrapping" andBool says(wrappingOperators) ==String "no")
      orBool (O ==K rightUnsigned andBool says(unsignedShift) ==String "no")
  rule apply(O, A, B) => applyNumbers(O, A, B)
    requires language ==String "javascript" andBool group(O) =/=String "wrapping"
  rule apply(O, A, B) => applyPointers(O, A, B)
    requires language =/=String "javascript" andBool hasPointer(A, B) andBool group(O) =/=String "wrapping"
  rule apply(O, A, B) => shift(O, promoted(typeOf(A)), to(promoted(typeOf(A)), A), B)
    requires language =/=String "javascript" andBool notBool hasPointer(A, B) andBool group(O) ==String "shift"
     andBool isInteger(promoted(typeOf(A))) andBool isInteger(promoted(typeOf(B)))
     andBool (O =/=K rightUnsigned orBool says(unsignedShift) ==String "yes")
  rule apply(O, A, B) => compute(O, meeting(A, B), to(meeting(A, B), A), to(meeting(A, B), B))
    requires language =/=String "javascript" andBool notBool hasPointer(A, B) andBool group(O) =/=String "shift"
     andBool isNumber(meeting(A, B))
     andBool (group(O) =/=String "wrapping" orBool says(wrappingOperators) ==String "yes")
  rule apply(O, val(A, bool), val(B, bool)) => compute(O, bool, A, B)
    requires language =/=String "javascript" andBool promoted(bool) ==K bool
     andBool (group(O) ==String "bits" orBool O ==K equal orBool O ==K notEqual
              orBool (group(O) ==String "comparison" andBool language ==String "rust"))
  rule apply(_, _, _) => noOperator [owise]

  syntax Bool ::= "hasPointer" "(" Value "," Value ")" [function, total]
  rule hasPointer(A, B) => kind(typeOf(A)) ==String "pointer" orBool kind(typeOf(B)) ==String "pointer"

  // Both numbers have this type already.
  syntax Outcome ::= "compute" "(" Operator "," Type "," Bits "," Bits ")" [function]
  rule compute(O, T, A, B)
    => defined(says(signedOverflow) ==String "wraps" orElseBool notBool signedOverflows(O, A, B),
                                      val(wrapping(O, A, B), T), "a signed overflow")
    requires group(O) ==String "arithmetic" andBool kind(T) ==String "signed"
  rule compute(O, T, A, B)
    => defined(says(unsignedOverflow) ==String "wraps" orElseBool notBool unsignedOverflows(O, A, B),
                                      val(wrapping(O, A, B), T), "an unsigned overflow")
    requires group(O) ==String "arithmetic" andBool kind(T) ==String "unsigned"
  rule compute(O, T, A, B) => val(wrapping(O, A, B), T)
    requires group(O) ==String "wrapping" andBool isInteger(T)
  rule compute(plus, T, A, B)  => val(fadd(A, B), T) requires kind(T) ==String "float"
  rule compute(minus, T, A, B) => val(fsub(A, B), T) requires kind(T) ==String "float"
  rule compute(times, T, A, B) => val(fmul(A, B), T) requires kind(T) ==String "float"
  rule compute(over, T, A, B)  => val(fdiv(A, B), T) requires kind(T) ==String "float"
  rule compute(O, T, A, B) => divide(O, T, A, B)
    requires group(O) ==String "division" andBool isInteger(T) andBool notBool B ==Bits bits(0, width(B))
  rule compute(O, T, _, B) => undefined("a division by zero")
    requires group(O) ==String "division" andBool isInteger(T) andBool B ==Bits bits(0, width(B))
  rule compute(and, T, A, B) => val(A &Bits B, T)   requires kind(T) =/=String "float"
  rule compute(or, T, A, B)  => val(A |Bits B, T)   requires kind(T) =/=String "float"
  rule compute(xor, T, A, B) => val(A xorBits B, T) requires kind(T) =/=String "float"
  rule compute(O, T, A, B) => truth(compare(O, kind(T), A, B)) requires group(O) ==String "comparison"
  rule compute(_, _, _, _) => noOperator [owise]

  syntax Bits ::= "wrapping" "(" Operator "," Bits "," Bits ")" [function]
  rule wrapping(plus, A, B)          => A +Bits B
  rule wrapping(minus, A, B)         => A -Bits B
  rule wrapping(times, A, B)         => A *Bits B
  rule wrapping(plusWrapping, A, B)  => A +Bits B
  rule wrapping(minusWrapping, A, B) => A -Bits B
  rule wrapping(timesWrapping, A, B) => A *Bits B

  syntax Bool ::= "signedOverflows" "(" Operator "," Bits "," Bits ")"   [function]
                | "unsignedOverflows" "(" Operator "," Bits "," Bits ")" [function]
  rule signedOverflows(plus, A, B)  => addOverflows(A, B)
  rule signedOverflows(minus, A, B) => subOverflows(A, B)
  rule signedOverflows(times, A, B) => mulOverflows(A, B)
  rule unsignedOverflows(plus, A, B)  => A +Bits B <uBits A
  rule unsignedOverflows(minus, A, B) => A <uBits B
  rule unsignedOverflows(times, A, B)
    => notBool zext(A, 2 *Int width(A)) *Bits zext(B, 2 *Int width(A)) ==Bits zext(A *Bits B, 2 *Int width(A))

  // The second number isn't 0. The table doesn't matter for unsigned numbers.
  syntax Outcome ::= "divide" "(" Operator "," Type "," Bits "," Bits ")" [function]
  rule divide(over, T, A, B)   => val(A /uBits B, T) requires kind(T) ==String "unsigned"
  rule divide(modulo, T, A, B) => val(A %uBits B, T) requires kind(T) ==String "unsigned"
  rule divide(over, T, A, B)   => dividable(A, B, val(A /sBits B, T)) requires kind(T) ==String "signed"
  rule divide(modulo, T, A, B) => dividable(A, B, val(A %sBits B, T)) requires kind(T) ==String "signed"
  syntax Outcome ::= "dividable" "(" Bits "," Bits "," Outcome ")" [function]
  rule dividable(A, B, V)
    => defined(says(smallestByMinusOne) ==String "wraps" orElseBool notBool divOverflows(A, B),
                                     V, "a division of the smallest number by -1")

  syntax Bool ::= "compare" "(" Operator "," String "," Bits "," Bits ")" [function]
  rule compare(greater, Kind, A, B)      => compare(less, Kind, B, A)
  rule compare(greaterEqual, Kind, A, B) => compare(lessEqual, Kind, B, A)
  rule compare(notEqual, Kind, A, B)     => notBool compare(equal, Kind, A, B)
  rule compare(equal, "float", A, B)     => feq(A, B)
  rule compare(less, "float", A, B)      => flt(A, B)
  rule compare(lessEqual, "float", A, B) => fle(A, B)
  rule compare(equal, Kind, A, B)        => A ==Bits B   requires Kind =/=String "float"
  rule compare(less, "signed", A, B)     => A <sBits B
  rule compare(lessEqual, "signed", A, B) => A <=sBits B
  rule compare(less, Kind, A, B)         => A <uBits B
    requires Kind =/=String "float" andBool Kind =/=String "signed"
  rule compare(lessEqual, Kind, A, B)    => A <=uBits B
    requires Kind =/=String "float" andBool Kind =/=String "signed"

  // The number of bits can have any integer type. If it is negative, it is too large as well.
  syntax Outcome ::= "shift" "(" Operator "," Type "," Bits "," Value ")" [function]
  rule shift(O, T, A, By) => shifted(O, T, A, masked(to(typeOf(By), By), width(A)))
    requires says(oversizedShift) ==String "masked"
  rule shift(O, T, A, By) => defined(to(typeOf(By), By) <uBits bits(width(A), bitsOf(typeOf(By))),
                                     shifted(O, T, A, to(typeOf(By), By)), "a shift by too many bits")
    requires says(oversizedShift) ==String "undefined"
  syntax Bits ::= "masked" "(" Bits "," Int ")" [function]
  rule masked(By, Width) => By &Bits bits(Width -Int 1, width(By))
  syntax Outcome ::= "shifted" "(" Operator "," Type "," Bits "," Bits ")" [function]
  rule shifted(left, T, A, By)
    => defined(kind(T) ==String "unsigned"
               orElseBool (says(leftShiftOfSign) ==String "wraps" orElseBool keepsSign(A, By)),
               val(A <<Bits By, T), "a left shift that changes the sign or loses bits")
  rule shifted(right, T, A, By) => val(A >>aBits By, T) requires kind(T) ==String "signed"
  rule shifted(right, T, A, By) => val(A >>lBits By, T) requires kind(T) ==String "unsigned"
  rule shifted(rightUnsigned, T, A, By) => val(A >>lBits By, T)
  syntax Bool ::= "keepsSign" "(" Bits "," Bits ")" [function]
  rule keepsSign(A, By) => bits(0, width(A)) <=sBits A andBool (A <<Bits By) >>aBits By ==Bits A
                           andBool bits(0, width(A)) <=sBits (A <<Bits By)

  // Pointers. An index counts in elements.
  syntax Outcome ::= "applyPointers" "(" Operator "," Value "," Value ")" [function]
  rule applyPointers(plus, val(A, T *), B)  => val(A +Bits scaled(B, T), T *)
    requires isInteger(typeOf(B)) andBool T =/=K void
  rule applyPointers(plus, A, val(B, T *))  => val(B +Bits scaled(A, T), T *)
    requires isInteger(typeOf(A)) andBool T =/=K void
  rule applyPointers(minus, val(A, T *), B) => val(A -Bits scaled(B, T), T *)
    requires isInteger(typeOf(B)) andBool T =/=K void
  rule applyPointers(minus, val(A, T *), val(B, T *))
    => val(sext(A -Bits B, 64) /sBits bits(bitsOf(T) /Int 8, 64), int64)
    requires T =/=K void
  rule applyPointers(O, val(A, _ *), val(B, _ *)) => truth(compare(O, "pointer", A, B))
    requires group(O) ==String "comparison"
  rule applyPointers(O, val(A, _ *), 0) => truth(compare(O, "pointer", A, bits(0, addressWidth)))
    requires group(O) ==String "comparison"
  rule applyPointers(O, 0, val(B, _ *)) => truth(compare(O, "pointer", bits(0, addressWidth), B))
    requires group(O) ==String "comparison"
  rule applyPointers(_, _, _) => noOperator [owise]
  syntax Bits ::= "scaled" "(" Value "," Type ")" [function]
  rule scaled(I:Int, T) => bits(I *Int (bitsOf(T) /Int 8), addressWidth)
  rule scaled(val(B, U), T) => extend(B, U, addressWidth) *Bits bits(bitsOf(T) /Int 8, addressWidth)

  // JavaScript. Every number is a float of 64 bits, and bits are those of a signed integer of 32.
  syntax Bits ::= "js" "(" Value ")" [function]
                | "jsBits" "(" Bits ")" [function]
  rule js(I:Int) => int2float(I, 64)
  rule js(val(B, float64)) => B
  rule js(val(B, bool)) => int2float(unsigned(B), 64)
  rule jsBits(B) => bits(float2int(B), 32) requires isFinite(B)
  rule jsBits(B) => 0p32 requires notBool isFinite(B)
  syntax Value ::= "jsInt" "(" Bits ")" [function]
  rule jsInt(B) => val(int2float(signed(B), 64), float64)

  syntax Outcome ::= "applyNumbers" "(" Operator "," Value "," Value ")" [function]
  rule applyNumbers(plus, A, B)   => val(fadd(js(A), js(B)), float64)
  rule applyNumbers(minus, A, B)  => val(fsub(js(A), js(B)), float64)
  rule applyNumbers(times, A, B)  => val(fmul(js(A), js(B)), float64)
  rule applyNumbers(over, A, B)   => val(fdiv(js(A), js(B)), float64)
  rule applyNumbers(modulo, A, B) => jsRemainder(js(A), js(B))
  rule applyNumbers(and, A, B)    => jsInt(jsBits(js(A)) &Bits jsBits(js(B)))
  rule applyNumbers(or, A, B)     => jsInt(jsBits(js(A)) |Bits jsBits(js(B)))
  rule applyNumbers(xor, A, B)    => jsInt(jsBits(js(A)) xorBits jsBits(js(B)))
  rule applyNumbers(left, A, B)   => jsInt(jsBits(js(A)) <<Bits masked(jsBits(js(B)), 32))
  rule applyNumbers(right, A, B)  => jsInt(jsBits(js(A)) >>aBits masked(jsBits(js(B)), 32))
  rule applyNumbers(rightUnsigned, A, B)
    => val(int2float(unsigned(jsBits(js(A)) >>lBits masked(jsBits(js(B)), 32)), 64), float64)
  rule applyNumbers(O, A, B) => truth(compare(O, "float", js(A), js(B)))
    requires group(O) ==String "comparison"

  // The rest has the sign of the first number.
  syntax Outcome ::= "jsRemainder" "(" Bits "," Bits ")" [function]
  rule jsRemainder(A, B) => val(fdiv(int2float(0, 64), int2float(0, 64)), float64)
    requires notBool isFinite(A) orBool fnan(B) orBool feq(B, int2float(0, 64))
  rule jsRemainder(A, B) => val(A, float64)
    requires isFinite(A) andBool notBool isFinite(B) andBool notBool fnan(B)
  rule jsRemainder(A, B) => val(withSignOf(A, int2float(float2int(A) %Int float2int(B), 64)), float64)
    requires isFinite(A) andBool isFinite(B) andBool notBool feq(B, int2float(0, 64))
     andBool feq(ftrunc(A), A) andBool feq(ftrunc(B), B)
  rule jsRemainder(_, _) => unspecified("the rest of a division of fractions, which isn't supported") [owise]
  syntax Bits ::= "withSignOf" "(" Bits "," Bits ")" [function]
  rule withSignOf(A, B) => (fabs(B)) |Bits (A &Bits smallest(64))

  // Operators with one operand.
  syntax Outcome ::= "negated" "(" Value ")"  [function, symbol(negated)]
                   | "inverted" "(" Value ")" [function, symbol(inverted)]
  rule negated(I:Int) => 0 -Int I requires language =/=String "javascript"
  rule negated(V) => val(fneg(js(V)), float64) requires language ==String "javascript" andBool V =/=K 0
  rule negated(0) => val(fneg(int2float(0, 64)), float64) requires language ==String "javascript"
  rule negated(val(B, T)) => val(fneg(B), T)
    requires language =/=String "javascript" andBool kind(T) ==String "float"
  rule negated(val(B, T)) => apply(minus, val(bits(0, bitsOf(promoted(T))), promoted(T)), val(B, T))
    requires language =/=String "javascript" andBool isInteger(promoted(T))
     andBool (language =/=String "rust" orBool kind(T) ==String "signed")
  rule negated(_) => noOperator [owise]
  rule inverted(V) => jsInt(~Bits jsBits(js(V))) requires language ==String "javascript"
  // Where a plain number has a type of its own, the result has that type: ~2147483647 is an int in C.
  rule inverted(I:Int) => inverted(val(to(typeOf(I), I), typeOf(I)))
    requires says(implicitConversion) ==String "any"
  rule inverted(I:Int) => -1 -Int I
    requires language =/=String "javascript" andBool says(implicitConversion) =/=String "any"
  rule inverted(val(B, T)) => val(~Bits to(promoted(T), val(B, T)), promoted(T))
    requires language =/=String "javascript" andBool isInteger(promoted(T))
  rule inverted(_) => noOperator [owise]
endmodule

module TREE-PROGRAMS
  imports TREE-VALUES
  imports SET
  imports ID

  syntax Exp ::= Value
  syntax KResult ::= Value
  syntax KItem ::= Outcome

  configuration
    <tree>
      <k> begin($PGM:Function, $INPUT:Input) </k>
      <at> 0 </at>
      <locals> .Map </locals>
      <memory> nowhere </memory>
      <calls> .List </calls>
      <answers> .List </answers>
      <externs> .Map </externs>
      <result> void </result>
      // For rewrite rules: every variable in the rule, what the last hole has left, and the
      // variables and the memory just after it.
      <variables> .List </variables>
      <left> nowhere </left>
      <since> .K </since>
    </tree>

  // The start. Arguments come as bits, and there is one for each parameter.

  // The type of a variable and its value, if it has one.
  syntax Local ::= "local" "(" Type "," Value ")" | "local" "(" Type ")"

  syntax KItem ::= "begin" "(" Function "," Input ")"
                 | "endOfFunction"
  rule <k> begin(Known T _ (Ps) Body, input(Arguments, M, Answers, _)) => Body ~> endOfFunction </k>
       <locals> _ => parameters(Ps, fitted(Arguments, widthsOf(Ps))) </locals>
       <memory> _ => M </memory>
       <answers> _ => Answers </answers>
       <externs> _ => externs(Known) </externs>
       <result> _ => T </result>
  rule <k> endOfFunction => returned </k> <result> void </result>
  rule <k> endOfFunction => unspecified("the result of a function that ends without `return`") </k>
       <result> T </result>
    requires T =/=K void

  // How many bits each argument has.
  syntax List ::= "parameterWidths" "(" Function ")" [function, symbol(parameterWidths)]
                | "widthsOf" "(" Params ")"          [function]
  rule parameterWidths(_ _ _ (Ps) _) => widthsOf(Ps)
  rule widthsOf(.Params) => .List
  rule widthsOf(T _, Ps) => ListItem(bitsOf(T)) widthsOf(Ps)

  syntax Map ::= "parameters" "(" Params "," List ")" [function]
               | "externs" "(" Externs ")"            [function]
  rule parameters(.Params, .List) => .Map
  rule parameters((T X, Ps), ListItem(B:Bits) Bs) => parameters(Ps, Bs)[X <- local(T, received(B, T))]
  rule externs(.Externs) => .Map
  rule externs((extern Address T X (Ts);) Es) => externs(Es)[X <- extern Address T X (Ts);]

  // A value that comes from outside, and one that goes there.
  syntax Value ::= "received" "(" Bits "," Type ")" [function]
  rule received(B, T) => val(B, T)
    requires language =/=String "javascript" orBool T ==K bool orBool T ==K float64
  rule received(B, T) => val(int2float(number(B, T), 64), float64)
    requires language ==String "javascript" andBool isInteger(T)
  syntax Outcome ::= "sent" "(" Value "," Type ")" [function]
  rule sent(V, T) => implicit(V, T) requires language =/=String "javascript"
  rule sent(val(B, T), T) => val(B, T) requires language ==String "javascript"
  rule sent(V, T) => sentNumber(js(V), T)
    requires language ==String "javascript" andBool typeOf(V) =/=K T andBool isNumber(T)
  rule sent(I:Int, T) => sentNumber(js(I), T) requires language ==String "javascript" andBool isNumber(T)
  rule sent(_, _) => unspecified("a value of another type than the function has") [owise]
  syntax Outcome ::= "sentNumber" "(" Bits "," Type ")" [function]
  rule sentNumber(B, float64) => val(B, float64)
  rule sentNumber(B, T) => val(bits(float2int(B), bitsOf(T)), T)
    requires isInteger(T) andBool (isFinite(B) andThenBool (feq(ftrunc(B), B) andBool fits(float2int(B), T)))
  rule sentNumber(_, _) => unspecified("a number that the type of the result can't hold") [owise]

  // What a hint says about a variable.
  syntax Bits ::= "valueOf" "(" Id "," TreeCell ")" [function, symbol(valueOf)]
  rule valueOf(X, <tree>... <locals> ... X |-> local(_, val(B, _)) ... </locals> ...</tree>) => B

  // The end. Nothing that was still to be done happens.

  rule <k> _:End ~> (_:KItem ~> _ => .K) </k>

  // Statements.

  rule <k> @ N S => S ...</k> <at> _ => N </at>
  rule <k> .Stmts => .K ...</k>
  rule <k> S:Stmt Ss:Stmts => S ~> Ss ...</k>
  rule <k> ; => .K ...</k>

  // Variables can't be hidden by others with the same name. So those that are left at the end of a
  // block are those that were there at its start.
  syntax KItem ::= "endOfBlock" "(" Set ")"
  rule <k> { Ss } => Ss ~> endOfBlock(keys(Locals)) ...</k> <locals> Locals </locals>
  rule <k> endOfBlock(Names) => .K ...</k>
       <locals> Locals => removeAll(Locals, keys(Locals) -Set Names) </locals>

  syntax Stmt ::= "define" "(" Type "," Id "," Exp ")" [strict(3)]
  rule <k> T X = E; => define(T, X, ordered(E)) ...</k> <locals> Locals </locals>
    requires notBool X in_keys(Locals)
  rule <k> define(T, X, V:Value) => implicit(V, T) ~> defined(T, X) ...</k>
  syntax KItem ::= "defined" "(" Type "," Id ")"
  rule <k> V:Value ~> defined(T, X) => .K ...</k>
       <locals> Locals => Locals[X <- local(typeFor(T, V), V)] </locals>
  syntax Type ::= "typeFor" "(" Type "," Value ")" [function, total]
  rule typeFor(var, V) => typeOf(V)
  rule typeFor(T, _) => T [owise]
  rule <k> T X; => .K ...</k> <locals> Locals => Locals[X <- local(T)] </locals>
    requires notBool X in_keys(Locals)
  rule <k> _:Type X = _; ~> _ => unspecified("a variable that hides another one, which isn't supported") </k>
       <locals> Locals </locals>
    requires X in_keys(Locals)
  rule <k> _:Type X; ~> _ => unspecified("a variable that hides another one, which isn't supported") </k>
       <locals> Locals </locals>
    requires X in_keys(Locals)

  syntax Stmt ::= "ignore" "(" Exp ")" [strict]
  rule <k> E:Exp ; => ignore(ordered(E)) ...</k>
  rule <k> ignore(_:Value) => .K ...</k>
  rule <k> ignore(nothing) => .K ...</k>

  syntax KItem ::= "test" "(" Exp "," K "," K ")" [strict(1)]
  rule <k> if (E) S => test(ordered(E), S, .K) ...</k>
  rule <k> if (E) S else R => test(ordered(E), S, R) ...</k>
  rule <k> test(V:Value, Then, Else) => choose(isTrue(V), Then, Else) ...</k> requires isCondition(V)
  rule <k> test(V:Value, _, _) => noConversion ...</k> requires notBool isCondition(V)

  // Loops. Each round starts at the place of the loop. The last argument of `turn` is what comes after
  // each round, and `do` tests its condition after it.
  syntax KItem ::= "turn" "(" Int "," Exp "," Stmt "," K ")"
                 | "turn" "(" Int "," Stmt "," Exp ")"
                 | "endOfLoop" "(" Set ")"
                 | "endOfRound" "(" Set ")"
  rule <k> while (E) S => turn(At, E, S, .K) ~> endOfLoop(keys(Locals)) ...</k>
       <at> At </at>
       <locals> Locals </locals>
  rule <k> do S while (E); => turn(At, S, E) ~> endOfLoop(keys(Locals)) ...</k>
       <at> At </at>
       <locals> Locals </locals>
  rule <k> for (First E; Step) S => First ~> turn(At, E, S, Step;) ~> endOfLoop(keys(Locals)) ...</k>
       <at> At </at>
       <locals> Locals </locals>
  rule <k> turn(At, E, S, Step)
        => enter(At) ~> test(ordered(E), S ~> endOfRound(keys(Locals)) ~> Step ~> turn(At, E, S, Step), .K) ...</k>
       <locals> Locals </locals>
  rule <k> turn(At, S, E)
        => enter(At) ~> S ~> endOfRound(keys(Locals)) ~> test(ordered(E), turn(At, S, E), .K) ...</k>
       <locals> Locals </locals>
  rule <k> enter(At) => .K ...</k> <at> _ => At </at>
  rule <k> endOfRound(Names) => endOfBlock(Names) ...</k>
  rule <k> endOfLoop(Names) => endOfBlock(Names) ...</k>
  rule <k> break; ~> endOfLoop(Names) => endOfBlock(Names) ...</k>
  rule <k> break; ~> (I:KItem => .K) ...</k> requires notBool isEndOfLoop(I)
  rule <k> continue; ~> endOfRound(Names) => endOfBlock(Names) ...</k>
  rule <k> continue; ~> (I:KItem => .K) ...</k> requires notBool isEndOfRound(I)
  syntax Bool ::= "isEndOfLoop" "(" KItem ")"  [function, total]
                | "isEndOfRound" "(" KItem ")" [function, total]
  rule isEndOfLoop(endOfLoop(_)) => true
  rule isEndOfLoop(_) => false [owise]
  rule isEndOfRound(endOfRound(_)) => true
  rule isEndOfRound(_) => false [owise]

  syntax Stmt ::= "leave" "(" Exp ")" [strict]
  rule <k> return; ~> _ => returned </k> <result> void </result>
  rule <k> return E; => leave(ordered(E)) ...</k>
  // The result of a piece of code can have any type.
  syntax Type ::= "anything"
  rule <k> leave(V:Value) ~> _ => sent(V, T) ~> leaving </k> <result> T </result>
    requires T =/=K anything
  syntax KItem ::= "leaving"
  rule <k> val(B, _) ~> leaving => returned(B) </k>

  // The code in a hole of a rewrite rule, with its type, its number, and what is known about it:
  // whether it changes nothing, whether it always has a value, and which variables it doesn't use
  // or doesn't change. A statement also says whether the one after it always comes next.
  syntax Exp ::= "hole" "(" Id "," Type "," Int "," Traits ")" [symbol(codeHole)]
  syntax Stmt ::= "statementsOf" "(" Id "," Int "," Traits "," Bool ")"
  syntax Traits ::= "traits" "(" Bool "," Bool "," Set "," Set ")"

  // The order in which operands are worked out.

  // Checks a whole expression, unless the language has an order for it.
  syntax Exp ::= "ordered" "(" Exp ")"
  rule <k> ordered(E) => E ...</k>
    requires says(orderOfOperands) ==String "left" orElseBool isFine(effects(E))
  rule <k> ordered(E) ~> _ => unspecified("the order in which the parts of an expression are worked out") </k>
    requires notBool (says(orderOfOperands) ==String "left" orElseBool isFine(effects(E)))

  // What an expression reads and what it assigns to, as names or "memory", whether it calls
  // something, and whether its value is the same in every order.
  syntax Effects ::= "effects" "(" Set "," Set "," Bool "," Bool ")"
                   | "effects" "(" Exp ")"                  [function]
                   | "together" "(" Effects "," Effects ")" [function]
                   | "first" "(" Effects "," Effects ")"    [function]
                   | "assigning" "(" Exp "," Effects "," Effects "," Bool ")" [function]
                   | "effectsOfAll" "(" Exps ")"            [function]
  syntax Bool ::= "isFine" "(" Effects ")" [function]
                | "canMeet" "(" Effects "," Effects ")" [function]
  rule isFine(effects(_, _, _, Fine)) => Fine
  // In any order.
  rule together(effects(R1, W1, C1, F1), effects(R2, W2, C2, F2))
    => effects(R1 |Set R2, W1 |Set W2, C1 orBool C2,
               F1 andBool F2 andBool canMeet(effects(R1, W1, C1, F1), effects(R2, W2, C2, F2))
                             andBool canMeet(effects(R2, W2, C2, F2), effects(R1, W1, C1, F1)))
  // One after the other.
  rule first(effects(R1, W1, C1, F1), effects(R2, W2, C2, F2))
    => effects(R1 |Set R2, W1 |Set W2, C1 orBool C2, F1 andBool F2)
  // A called function can use the memory, but no variable.
  rule canMeet(effects(_, W1, C1, _), effects(R2, W2, C2, _))
    => intersectSet(W1, R2 |Set W2) ==K .Set andBool notBool (C1 andBool (C2 orBool "memory" in (R2 |Set W2)))
       andBool (notBool "everything" in W1 orBool R2 |Set W2 ==K .Set)
       andBool (notBool "everything" in (R2 |Set W2) orBool W1 ==K .Set)

  syntax Effects ::= "none" [function]
  rule none => reading(.Set)
  syntax Effects ::= "reading" "(" Set ")" [function]
  rule reading(Names) => effects(Names, .Set, false, true)
  rule effects(X:Id) => reading(SetItem(X))
  rule effects(A && B) => first(effects(A), effects(B))
  rule effects(A || B) => first(effects(A), effects(B))
  rule effects(A ? B : C) => first(effects(A), first(effects(B), effects(C)))
  rule effects(_:Id (Es)) => first(effectsOfAll(Es), effects(.Set, .Set, true, true))
  rule effects(indirect < _ > (E) (Es))
    => first(together(effects(E), effectsOfAll(Es)), effects(.Set, .Set, true, true))
  rule effectsOfAll(.Exps) => none
  rule effectsOfAll(E, Es) => together(effects(E), effectsOfAll(Es))
  rule effects(* E) => first(effects(E), reading(SetItem("memory")))
  rule effects(A [ B ])
    => first(together(effects(A), effects(B)), reading(SetItem("memory")))
  rule effects(A = B) => assigning(A, ofPlace(A), effects(B), false)
  rule effects(A _:Update B) => assigning(A, ofPlace(A), effects(B), true)
  rule effects(A ++) => assigning(A, ofPlace(A), none, true)
  rule effects(A --) => assigning(A, ofPlace(A), none, true)
  rule effects(++ A) => assigning(A, ofPlace(A), none, true)
  rule effects(-- A) => assigning(A, ofPlace(A), none, true)
  rule effects(- A) => effects(A)
  rule effects(~ A) => effects(A)
  rule effects(! A) => effects(A)
  rule effects((_:Type) A) => effects(A)
  rule effects(hole(_, _, _, traits(true, _, _, _))) => reading(SetItem("everything"))
  rule effects(hole(_, _, _, traits(false, _, _, _)))
    => effects(SetItem("everything"), SetItem("everything"), true, true)
  rule effects(E) => effectsOfBoth(operands(E)) requires isOperation(E)
  rule effects(_) => none [owise]
  syntax Effects ::= "effectsOfBoth" "(" Exp ")" [function]
  rule effectsOfBoth(binary(_, A, B)) => together(effects(A), effects(B))

  // What it takes to find the place that is assigned to.
  syntax Effects ::= "ofPlace" "(" Exp ")" [function]
  rule ofPlace(_:Id) => none
  rule ofPlace(* E) => effects(E)
  rule ofPlace(A [ B ]) => together(effects(A), effects(B))
  syntax KItem ::= "target" "(" Exp ")" [function]
  rule target(X:Id) => X
  rule target(_) => "memory" [owise]
  // The assignment itself comes last. An update also reads the place, at any time.
  rule assigning(A, Place, Value, IsUpdate)
    => withTarget(target(A), IsUpdate, #if says(orderOfAssignment) ==String "any"
         #then together(first(Place, reading(#if IsUpdate #then SetItem(target(A)) #else .Set #fi)), Value)
         #else first(Value, Place) #fi)
  syntax Effects ::= "withTarget" "(" KItem "," Bool "," Effects ")" [function]
  rule withTarget(X, _, effects(R, W, C, Fine))
    => effects(R, W |Set SetItem(X), C, Fine andBool (says(orderOfAssignment) =/=String "any" orBool notBool X in W))

  // Expressions.

  rule <k> true => val(1p8, bool) ...</k>
  rule <k> false => val(0p8, bool) ...</k>
  rule <k> float(B) => val(B, #if width(B) ==Int 32 #then float32 #else float64 #fi) ...</k>
  rule <k> X:Id => V ...</k> <locals> ... X |-> local(_, V) ... </locals>
  rule <k> X:Id ~> _ => undefined("the value of a variable that has none yet") </k>
       <locals> ... X |-> local(_) ... </locals>

  // An operator and its operands.
  syntax Exp ::= "binary" "(" Operator "," Exp "," Exp ")" [seqstrict(2, 3)]
  syntax Exp ::= "operands" "(" Exp ")" [function]
  rule operands(A * B)   => binary(times, A, B)
  rule operands(A / B)   => binary(over, A, B)
  rule operands(A % B)   => binary(modulo, A, B)
  rule operands(A + B)   => binary(plus, A, B)
  rule operands(A - B)   => binary(minus, A, B)
  rule operands(A *% B)  => binary(timesWrapping, A, B)
  rule operands(A +% B)  => binary(plusWrapping, A, B)
  rule operands(A -% B)  => binary(minusWrapping, A, B)
  rule operands(A << B)  => binary(left, A, B)
  rule operands(A >> B)  => binary(right, A, B)
  rule operands(A >>> B) => binary(rightUnsigned, A, B)
  rule operands(A < B)   => binary(less, A, B)
  rule operands(A <= B)  => binary(lessEqual, A, B)
  rule operands(A > B)   => binary(greater, A, B)
  rule operands(A >= B)  => binary(greaterEqual, A, B)
  rule operands(A == B)  => binary(equal, A, B)
  rule operands(A != B)  => binary(notEqual, A, B)
  rule operands(A & B)   => binary(and, A, B)
  rule operands(A ^ B)   => binary(xor, A, B)
  rule operands(A | B)   => binary(or, A, B)
  syntax Bool ::= "isOperation" "(" Exp ")" [function, total]
  rule isOperation(_ * _) => true
  rule isOperation(_ / _) => true
  rule isOperation(_ % _) => true
  rule isOperation(_ + _) => true
  rule isOperation(_ - _) => true
  rule isOperation(_ *% _) => true
  rule isOperation(_ +% _) => true
  rule isOperation(_ -% _) => true
  rule isOperation(_ << _) => true
  rule isOperation(_ >> _) => true
  rule isOperation(_ >>> _) => true
  rule isOperation(_ < _) => true
  rule isOperation(_ <= _) => true
  rule isOperation(_ > _) => true
  rule isOperation(_ >= _) => true
  rule isOperation(_ == _) => true
  rule isOperation(_ != _) => true
  rule isOperation(_ & _) => true
  rule isOperation(_ ^ _) => true
  rule isOperation(_ | _) => true
  rule isOperation(_) => false [owise]
  rule <k> E:Exp => operands(E) ...</k> requires isOperation(E)
  rule <k> binary(O, A:Value, B:Value) => apply(O, A, B) ...</k>

  syntax Exp ::= "negate" "(" Exp ")" [strict]
               | "invert" "(" Exp ")" [strict]
               | "convertTo" "(" Type "," Exp ")" [strict(2)]
  rule <k> - E:Exp => negate(E) ...</k>
  rule <k> negate(V:Value) => negated(V) ...</k>
  rule <k> ~ E:Exp => invert(E) ...</k>
  rule <k> invert(V:Value) => inverted(V) ...</k>
  // In Rust, `!` is also what `~` is elsewhere.
  rule <k> ! E:Exp => test(E, truth(false), truth(true)) ...</k> requires language =/=String "rust"
  rule <k> ! E:Exp => E ~> opposite ...</k> requires language ==String "rust"
  syntax KItem ::= "opposite"
  rule <k> val(B, bool) ~> opposite => val(B xorBits 1p8, bool) ...</k>
  rule <k> V:Value ~> opposite => inverted(V) ...</k> requires typeOf(V) =/=K bool
  rule <k> (T:Type) E:Exp => convertTo(T, E) ...</k>
  rule <k> convertTo(T, V:Value) => cast(V, T) ...</k>
  syntax Outcome ::= "cast" "(" Value "," Type ")" [function]
  rule cast(V, T) => convert(V, T) requires language =/=String "javascript"
  rule cast(_, _) => noConversion requires language ==String "javascript"

  // `&&`, `||` and `?:` work out only what they need. In JavaScript they give one of their operands.
  rule <k> A && B => test(A, test(B, truth(true), truth(false)), truth(false)) ...</k>
    requires language =/=String "javascript"
  rule <k> A || B => test(A, truth(true), test(B, truth(true), truth(false))) ...</k>
    requires language =/=String "javascript"
  rule <k> A && B => A ~> andThen(B) ...</k> requires language ==String "javascript"
  rule <k> A || B => A ~> orElse(B) ...</k>  requires language ==String "javascript"
  syntax KItem ::= "andThen" "(" Exp ")" | "orElse" "(" Exp ")"
  rule <k> V:Value ~> andThen(B) => choose(isTrue(V), B, V) ...</k>
  rule <k> V:Value ~> orElse(B) => choose(isTrue(V), V, B) ...</k>
  // Both sides have one type, even the one that isn't worked out.
  rule <k> A ? B : C => test(A, B, C) ...</k> requires says(narrowOperands) =/=String "to int"
  rule <k> A ? B : C => choice(A, B, C, side(staticType(B, Locals, Externs), staticType(C, Locals, Externs))) ...</k>
       <locals> Locals </locals>
       <externs> Externs </externs>
    requires says(narrowOperands) ==String "to int"
  syntax Exp ::= "choice" "(" Exp "," Exp "," Exp "," Type ")"
  rule <k> choice(A, B, C, T) => test(A, convertTo(T, B), convertTo(T, C)) ...</k> requires T =/=K void
  rule <k> choice(_, _, _, void) => noOperator ...</k>

  syntax Type ::= "side" "(" Type "," Type ")" [function, total]
  rule side(T, T) => T
  rule side(T, U) => common(T, U) requires T =/=K U andBool isNumber(common(T, U))
  rule side(T *, U) => T * requires isInteger(U)
  rule side(T, U *) => U * requires isInteger(T)
  rule side(_, _) => void [owise]

  // The type of an expression that isn't worked out, or `void` if it isn't known.
  syntax Type ::= "staticType" "(" Exp "," Map "," Map ")" [function]
  rule staticType(V:Value, _, _) => typeOf(V)
  rule staticType(_:Bool, _, _) => bool
  rule staticType(float(B), _, _) => #if width(B) ==Int 32 #then float32 #else float64 #fi
  rule staticType(hole(_, T, _, _), _, _) => T
  rule staticType(X:Id, (X |-> local(T, _)) _:Map, _) => T
  rule staticType(X:Id, (X |-> local(T)) _:Map, _) => T
  rule staticType(F:Id (_), _, (F |-> (extern _ T _ (_);)) _:Map) => T
  rule staticType(indirect < T > (_) (_), _, _) => T
  rule staticType((T:Type) _, _, _) => T
  rule staticType(* E, L, X) => element(staticType(E, L, X))
  rule staticType(A [ _ ], L, X) => element(staticType(A, L, X))
  rule staticType(- E, L, X) => promoted(staticType(E, L, X))
  rule staticType(~ E, L, X) => promoted(staticType(E, L, X))
  rule staticType(! _, _, _) => comparison
  rule staticType(_ && _, _, _) => comparison
  rule staticType(_ || _, _, _) => comparison
  rule staticType(_ ? B : C, L, X) => side(staticType(B, L, X), staticType(C, L, X))
  rule staticType(A = _, L, X) => staticType(A, L, X)
  rule staticType(A _:Update _, L, X) => staticType(A, L, X)
  rule staticType(A ++, L, X) => staticType(A, L, X)
  rule staticType(A --, L, X) => staticType(A, L, X)
  rule staticType(++ A, L, X) => staticType(A, L, X)
  rule staticType(-- A, L, X) => staticType(A, L, X)
  rule staticType(E, L, X) => typeOfOperation(operands(E), L, X) requires isOperation(E)
  rule staticType(_, _, _) => void [owise]
  syntax Type ::= "typeOfOperation" "(" Exp "," Map "," Map ")" [function]
                | "element" "(" Type ")" [function, total]
  rule typeOfOperation(binary(O, A, B), L, X) => resultType(O, staticType(A, L, X), staticType(B, L, X))
  rule element(T *) => T
  rule element(_) => void [owise]

  // Memory.

  syntax Exp ::= "content" "(" Exp ")" [strict]
  rule <k> * E:Exp => content(E) ...</k>
  rule <k> A [ B ] => content(A + B) ...</k>
  rule <k> content(val(B, T *)) => val(load(M, B, bitsOf(T), bigEndian), T) ...</k> <memory> M </memory>
    requires T =/=K void
  rule <k> content(V:Value) => noOperator ...</k> requires notBool isPlace(content(V))

  // Assignments. A place is a variable, or `content` with a pointer.

  syntax Bool ::= "isPlace" "(" Exp ")" [function, total]
  rule isPlace(_:Id) => true
  rule isPlace(content(val(_, T *))) => T =/=K void
  rule isPlace(_) => false [owise]

  syntax Exp ::= "place" "(" Exp ")" [function]
  rule place(X:Id) => X
  rule place(* E) => content(E)
  rule place(A [ B ]) => content(A + B)

  // Finds the place, and then does the rest with it.
  syntax KItem ::= "with" "(" Exp "," Then ")"
                 | "found" "(" Then ")"
  syntax Then ::= "put" "(" Exp ")"
                | "putBoth" "(" Operator "," Exp ")"
                | "step" "(" Operator ")"
                | "stepBack" "(" Operator ")"
  rule <k> with(X:Id, Next) => do(X, Next) ...</k>
  rule <k> with(content(E), Next) => E ~> found(Next) ...</k>
  rule <k> V:Value ~> found(Next) => do(content(V), Next) ...</k> requires isPlace(content(V))
  rule <k> V:Value ~> found(_) => noOperator ...</k> requires notBool isPlace(content(V))

  rule <k> A = B => with(place(A), put(B)) ...</k> requires says(orderOfAssignment) ==String "left"
  rule <k> A = B => B ~> puttingTo(place(A)) ...</k> requires says(orderOfAssignment) =/=String "left"
  rule <k> A U:Update B => with(place(A), putBoth(operator(U), B)) ...</k>
    requires says(orderOfAssignment) ==String "left"
  rule <k> A U:Update B => B ~> updating(place(A), operator(U)) ...</k>
    requires says(orderOfAssignment) =/=String "left"
  syntax KItem ::= "puttingTo" "(" Exp ")" | "updating" "(" Exp "," Operator ")"
  rule <k> V:Value ~> puttingTo(P) => with(P, put(V)) ...</k>
  rule <k> V:Value ~> updating(P, O) => with(P, putBoth(O, V)) ...</k>
  rule <k> ++ A => with(place(A), step(plus)) ...</k>
  rule <k> -- A => with(place(A), step(minus)) ...</k>
  rule <k> A ++ => with(place(A), stepBack(plus)) ...</k>
  rule <k> A -- => with(place(A), stepBack(minus)) ...</k>

  syntax Operator ::= "operator" "(" Update ")" [function]
  rule operator(+=) => plus
  rule operator(-=) => minus
  rule operator(*=) => times
  rule operator(/=) => over
  rule operator(%=) => modulo
  rule operator(<<=) => left
  rule operator(>>=) => right
  rule operator(>>>=) => rightUnsigned
  rule operator(&=) => and
  rule operator(|=) => or
  rule operator(^=) => xor

  syntax KItem ::= "do" "(" Exp "," Then ")"
  syntax Exp ::= "set" "(" Exp "," Exp ")"         [strict(2)]
               | "setCasting" "(" Exp "," Exp ")"  [strict(2)]
               | "setAfter" "(" Exp "," Exp "," Operator ")" [strict(2)]
  rule <k> do(P, put(E)) => set(P, E) ...</k>
  // An update converts like a cast, which matters in Java.
  rule <k> do(P, putBoth(O, E)) => setCasting(P, binary(O, P, E)) ...</k>
  rule <k> do(P, step(O)) => setCasting(P, binary(O, P, 1)) ...</k>
  // The value of `x++` is the old one.
  rule <k> do(P, stepBack(O)) => setAfter(P, P, O) ...</k>
  rule <k> setAfter(P, V:Value, O) => setCasting(P, binary(O, V, 1)) ~> instead(V) ...</k>
  syntax KItem ::= "instead" "(" Value ")"
  rule <k> _:Value ~> instead(V) => V ...</k>

  syntax KItem ::= "write" "(" Exp ")"
  rule <k> set(X:Id, V:Value) => implicit(V, typeOfLocal(Locals[X])) ~> write(X) ...</k>
       <locals> Locals </locals>
  rule <k> set(content(val(B, T *)), V:Value) => implicit(V, T) ~> write(content(val(B, T *))) ...</k>
  rule <k> setCasting(X:Id, V:Value) => updated(V, typeOfLocal(Locals[X])) ~> write(X) ...</k>
       <locals> Locals </locals>
  rule <k> setCasting(content(val(B, T *)), V:Value) => updated(V, T) ~> write(content(val(B, T *))) ...</k>
  syntax Outcome ::= "updated" "(" Value "," Type ")" [function]
  rule updated(V, T) => implicit(V, T) requires language ==String "javascript"
  rule updated(V, T) => convert(V, T) requires language =/=String "javascript"
  rule <k> V:Value ~> write(X:Id) => V ...</k>
       <locals> Locals => Locals[X <- local(typeOfLocal(Locals[X]), V)] </locals>
  rule <k> V:Value ~> write(content(val(Address, _))) => V ...</k>
       <memory> M => store(M, Address, to(typeOf(V), V), bigEndian) </memory>
  syntax Type ::= "typeOfLocal" "(" KItem ")" [function]
  rule typeOfLocal(local(T)) => T
  rule typeOfLocal(local(T, _)) => T

  // Calls.

  syntax Exp ::= "arguments" "(" Exps "," Types "," List ")"
  // What a function without a result gives. Only a statement can be made of it.
  syntax Nothing ::= "nothing"
  syntax Exp ::= Nothing
  syntax KResult ::= Nothing
  syntax KItem ::= "invoke" "(" Bits "," Type ")" | "argumentOfType" "(" Exps "," Type "," Types "," List ")"
  rule <k> F:Id (Es) => arguments(Es, Ts, .List) ~> invoke(bits(Address, addressWidth), T) ...</k>
       <externs> ... F |-> (extern Address T _ (Ts);) ... </externs>
  rule <k> F:Id (_) ~> _ => unspecified("a call of a function that wasn't declared") </k>
       <externs> Externs </externs>
    requires notBool F in_keys(Externs)
  rule <k> arguments((E, Es), (T, Ts), Done) => E ~> argumentOfType(Es, T, Ts, Done) ...</k>
  rule <k> V:Value ~> argumentOfType(Es, T, Ts, Done) => sent(V, T) ~> argument(Es, Ts, Done) ...</k>
  syntax KItem ::= "argument" "(" Exps "," Types "," List ")"
  rule <k> val(B, _) ~> argument(Es, Ts, Done) => arguments(Es, Ts, Done ListItem(B)) ...</k>
  rule <k> arguments(.Exps, .Types, Done) ~> invoke(Address, T) => gives(T, V) ...</k>
       <calls> ... .List => ListItem(called(Address, Done, M)) </calls>
       <answers> ListItem(answer(V, Written, _)) => .List ... </answers>
       <memory> M => after(M, Written, Done) </memory>
  syntax KItem ::= "gives" "(" Type "," Bits ")"
  rule <k> gives(void, _) => nothing ...</k>
  rule <k> gives(T, B) => received(lowBits(B, bitsOf(T)), T) ...</k> requires T =/=K void

  // The type of each argument is that of a cast around it.
  rule <k> indirect < T > (E) (Es) => E ~> indirectly(Es, T) ...</k>
  syntax KItem ::= "indirectly" "(" Exps "," Type ")"
  rule <k> val(B, _ *) ~> indirectly(Es, T) => arguments(Es, typesOf(Es, Locals, Externs), .List) ~> invoke(B, T) ...</k>
       <locals> Locals </locals>
       <externs> Externs </externs>
  syntax Types ::= "typesOf" "(" Exps "," Map "," Map ")" [function]
  rule typesOf(.Exps, _, _) => .Types
  rule typesOf((E, Es), L, X) => staticType(E, L, X), typesOf(Es, L, X)
endmodule

// Rewrite rules. The code in a hole is like a call of an unknown function, which can use and change
// the memory and every variable of the rule. What it does may only depend on those.
module TREE
  imports TREE-PROGRAMS

  // A rule as pairs of programs, one for each choice of types that gives the old code a meaning.
  // The conditions are expressions that are true, or one of those below. An expression in which a
  // hole is just a name can only talk about pure code. If it has no value, it isn't true.
  //
  //   pure(A)         A changes nothing and calls nothing
  //   total(A)        A always has a value, or S never does anything undefined
  //   ignores(A, x)   A doesn't use the variable x
  //   keeps(A, x)     A doesn't change x
  //   goesOn(S)       S doesn't return, and doesn't leave or restart a loop
  //   dead(x)         nobody uses x after this code
  //   x:int32         the type of a variable or a hole
  syntax List ::= "ruleCases" "(" Code "," Code "," Exps ")" [function, symbol(ruleCases)]
  syntax RuleCase ::= "ruleCase" "(" Function "," Function "," Map ")"
  syntax Function ::= "fragment" "(" Code "," List "," Map "," Exps ")"

  // All parts of a term that this constructor has made, each once, or all its words.
  syntax List ::= "partsOf" "(" KItem "," String ")" [function, hook(TERM.parts)]
  // Puts other terms in the place of some parts.
  syntax KItem ::= "exchange" "(" KItem "," Map ")" [function, hook(TERM.exchange)]

  syntax KItem ::= "both" "(" Code "," Code ")" | "all" "(" KItem "," Exps ")"
  rule ruleCases(A, B, Conditions)
    => casesOf(A, B, Conditions, namesWithoutType(partsOf(both(A, B), "untypedHole")) partsOf(both(A, B), ""),
               typesOf(typedHoles(all(both(A, B), Conditions)),
                       declared(partsOf(both(A, B), "declare") partsOf(both(A, B), "declareOnly")
                                partsOf(both(A, B), "statementHole"))))

  syntax List ::= "typedHoles" "(" KItem ")" [function]
  rule typedHoles(K) => partsOf(K, "typedHole") partsOf(K, "pointerHole")

  syntax List ::= "namesWithoutType" "(" List ")" [function]
  rule namesWithoutType(.List) => .List
  rule namesWithoutType(ListItem(X : Exp) Rest) => ListItem(X) namesWithoutType(Rest)
  // What the code declares has a type already, and a statement needs none.
  syntax Map ::= "declared" "(" List ")"       [function]
               | "typesOf" "(" List "," Map ")" [function]
  rule declared(.List) => .Map
  rule declared(ListItem(_:Type X = _;) Rest) => declared(Rest)[X <- void]
  rule declared(ListItem(_:Type X;) Rest) => declared(Rest)[X <- void]
  rule declared(ListItem(S : Stmt) Rest) => declared(Rest)[S <- void]
  rule typesOf(.List, Types) => Types
  rule typesOf(ListItem(X : T:Named) Rest, Types) => typesOf(Rest, Types[X <- T])
  rule typesOf(ListItem(X : (T:Type)) Rest, Types) => typesOf(Rest, Types[X <- T])

  // Tries every type for each name that has none.
  syntax List ::= "casesOf" "(" Code "," Code "," Exps "," List "," Map ")" [function]
                | "eachType" "(" Code "," Code "," Exps "," List "," Map "," List ")" [function]
                | "numberTypes" [function]
  rule casesOf(A, B, Cs, ListItem(X) Rest, Types) => casesOf(A, B, Cs, Rest, Types) requires X in_keys(Types)
  rule casesOf(A, B, Cs, ListItem(X) Rest, Types) => eachType(A, B, Cs, ListItem(X) Rest, Types, numberTypes)
    requires notBool X in_keys(Types)
  rule eachType(_, _, _, _, _, .List) => .List
  rule eachType(A, B, Cs, ListItem(X) Rest, Types, ListItem(T) Others)
    => casesOf(A, B, Cs, Rest, Types[X <- T]) eachType(A, B, Cs, ListItem(X) Rest, Types, Others)
  rule casesOf(A, B, Cs, .List, Types)
    => oneCase(A, B, Cs, Types, variablesOf(partsOf(both(A, B), ""), holesOf(partsOf(both(A, B), ""), A, B)),
               fillings(typedHoles(all(both(A, B), Cs)) partsOf(both(A, B), "untypedHole")
                        partsOf(both(A, B), "statementHole"), partsOf(both(A, B), ""), Types, Cs))
  rule numberTypes => ListItem(float64) ListItem(bool) requires language ==String "javascript"
  rule numberTypes => ListItem(int32) ListItem(int64) ListItem(int8) ListItem(int16) ListItem(uint16)
                      ListItem(bool) ListItem(float32) ListItem(float64)
    requires language ==String "java"
  rule numberTypes => ListItem(int32) ListItem(uint32) ListItem(int64) ListItem(uint64) ListItem(int8)
                      ListItem(uint8) ListItem(int16) ListItem(uint16) ListItem(bool) ListItem(float32)
                      ListItem(float64)
    requires language =/=String "javascript" andBool language =/=String "java"

  syntax Set ::= "holesOf" "(" List "," Code "," Code ")" [function]
               | "namesOf" "(" List ")"                   [function]
  rule holesOf(_, A, B) => namesOf(typedHoles(both(A, B)) partsOf(both(A, B), "untypedHole")
                                   partsOf(both(A, B), "statementHole"))
  rule namesOf(.List) => .Set
  rule namesOf(ListItem(X : _:Named) Rest) => SetItem(X) |Set namesOf(Rest)
  rule namesOf(ListItem(X : (_:Type)) Rest) => SetItem(X) |Set namesOf(Rest)
  rule namesOf(ListItem(X : Exp) Rest) => SetItem(X) |Set namesOf(Rest)
  rule namesOf(ListItem(X : Stmt) Rest) => SetItem(X) |Set namesOf(Rest)
  syntax List ::= "variablesOf" "(" List "," Set ")" [function]
  rule variablesOf(.List, _) => .List
  rule variablesOf(ListItem(X) Rest, Holes) => variablesOf(Rest, Holes) requires X in Holes
  rule variablesOf(ListItem(X) Rest, Holes) => ListItem(X) variablesOf(Rest, Holes) requires notBool X in Holes

  // What each hole becomes. Its number is that of its name.
  syntax Map ::= "fillings" "(" List "," List "," Map "," Exps ")" [function]
  syntax Exp ::= "filling" "(" Id "," List "," Map "," Exps ")"    [function]
  rule fillings(.List, _, _, _) => .Map
  rule fillings(ListItem(X : T:Named) Rest, Names, Types, Cs)
    => fillings(Rest, Names, Types, Cs)[X : T <- filling(X, Names, Types, Cs)]
  rule fillings(ListItem(X : (T:Type)) Rest, Names, Types, Cs)
    => fillings(Rest, Names, Types, Cs)[X : (T) <- filling(X, Names, Types, Cs)]
  rule fillings(ListItem(X : Exp) Rest, Names, Types, Cs)
    => fillings(Rest, Names, Types, Cs)[X : Exp <- filling(X, Names, Types, Cs)]
  rule fillings(ListItem(X : Stmt) Rest, Names, Types, Cs)
    => fillings(Rest, Names, Types, Cs)
         [X : Stmt <- statementsOf(X, indexOf(X, Names), traitsOf(X, Cs), isSaid("goesOn", X, Cs))]
  // The type of a variable is written like a hole, but only in a condition.
  rule filling(X, Names, Types, Cs) => hole(X, {Types[X]}:>Type, indexOf(X, Names), traitsOf(X, Cs))
  syntax Int ::= "indexOf" "(" Id "," List ")" [function]
  rule indexOf(_, .List) => 0
  rule indexOf(X, ListItem(X) _) => 0
  rule indexOf(X, ListItem(Y) Rest) => 1 +Int indexOf(X, Rest) requires X =/=K Y
  syntax Traits ::= "traitsOf" "(" Id "," Exps ")" [function]
  rule traitsOf(X, Cs)
    => traits(isSaid("pure", X, Cs), isSaid("total", X, Cs), listed("ignores", X, Cs), listed("keeps", X, Cs))

  syntax Bool ::= "isSaid" "(" String "," Id "," Exps ")"    [function]
                | "isTrait" "(" Exp ")"                      [function, total]
  syntax Set ::= "listed" "(" String "," Id "," Exps ")"     [function]
               | "idsOf" "(" Exps ")"                        [function]
  rule isSaid(_, _, .Exps) => false
  rule isSaid(Name, X, (F:Id (X:Id), _)) => true requires Id2String(F) ==String Name
  rule isSaid(Name, X, (_, Cs)) => isSaid(Name, X, Cs) [owise]
  rule listed(_, _, .Exps) => .Set
  rule listed(Name, X, (F:Id (X:Id, Xs), Cs)) => idsOf(Xs) |Set listed(Name, X, Cs) requires Id2String(F) ==String Name
  rule listed(Name, X, (_, Cs)) => listed(Name, X, Cs) [owise]
  rule idsOf(.Exps) => .Set
  rule idsOf(X:Id, Xs) => SetItem(X) |Set idsOf(Xs)
  rule isTrait(F:Id (_)) => Id2String(F) in (SetItem("pure") SetItem("total") SetItem("ignores")
                                            SetItem("keeps") SetItem("goesOn") SetItem("dead"))
  rule isTrait(_ : _:Named) => true
  rule isTrait(_ : (_:Type)) => true
  rule isTrait(_) => false [owise]

  syntax List ::= "oneCase" "(" Code "," Code "," Exps "," Map "," List "," Map ")" [function]
  rule oneCase(A, B, Cs, Types, Variables, Fillings)
    => ListItem(ruleCase(fragment({exchange(A, Fillings)}:>Code, Variables, Types, conditions(Cs, Fillings)),
                         fragment({exchange(B, Fillings)}:>Code, Variables, Types, conditions(Cs, Fillings)),
                         Types))
  syntax Exps ::= "conditions" "(" Exps "," Map ")" [function]
  rule conditions(.Exps, _) => .Exps
  rule conditions((E, Es), Fillings) => E, conditions(Es, Fillings) requires isTrait(E)
  rule conditions((E, Es), Fillings)
    => {exchange(E, Fillings byName(keys_list(Fillings), Fillings))}:>Exp, conditions(Es, Fillings)
    requires notBool isTrait(E)
  syntax Map ::= "byName" "(" List "," Map ")" [function]
  rule byName(.List, _) => .Map
  rule byName(ListItem(X : T:Named) Rest, Fillings) => byName(Rest, Fillings)[X <- Fillings[X : T]]
  rule byName(ListItem(X : (T:Type)) Rest, Fillings) => byName(Rest, Fillings)[X <- Fillings[X : (T)]]
  rule byName(ListItem(X : Exp) Rest, Fillings) => byName(Rest, Fillings)[X <- Fillings[X : Exp]]
  rule byName(ListItem(_ : Stmt) Rest, Fillings) => byName(Rest, Fillings)

  // How a piece of code starts. Every variable that it doesn't declare can have any value, or none.

  rule parameterWidths(fragment(_, _, _, _)) => .List
  syntax KItem ::= "assume" "(" Exps ")" | "endOfFragment"
  rule <k> begin(fragment(C, Variables, Types, Cs), input(_, M, Answers, R))
        => assume(Cs) ~> started(C) ~> endOfFragment </k>
       <locals> _ => atStart(Variables, 0, Types, R) </locals>
       <memory> _ => M </memory>
       <answers> _ => Answers </answers>
       <result> _ => anything </result>
       <variables> _ => alive(Variables, Cs) </variables>
       <left> _ => R </left>
       <since> _ => since(atStart(Variables, 0, Types, R), M) </since>
  syntax KItem ::= "since" "(" Map "," Memory ")"
  rule isEndOfLoop(endOfFragment) => true
  rule isEndOfRound(endOfFragment) => true
  syntax KItem ::= "started" "(" Code ")" [function]
  rule started(E:Exp) => ordered(E)
  rule started(Ss:Stmts) => Ss

  // A dead variable has its name in a list of its own.
  syntax List ::= "alive" "(" List "," Exps ")" [function]
  rule alive(.List, _) => .List
  rule alive(ListItem(X:Id) Rest, Cs) => ListItem(#if isSaid("dead", X, Cs) #then ListItem(X) #else X #fi) alive(Rest, Cs)

  // Where the unknown bytes are that a hole or the start has left: 16 for each hole, and then 16
  // for each variable.
  syntax Bits ::= "leftFor" "(" Memory "," Int "," Int ")" [function]
  rule leftFor(R, Place, Width) => load(R, bits(Place, addressWidth), Width, false)
  syntax Bool ::= "isSet" "(" Memory "," Int ")" [function]
  rule isSet(R, Place) => notBool leftFor(R, Place, 8) ==Bits 0p8
  syntax Value ::= "someValue" "(" Bits "," Type ")" [function]
  rule someValue(B, bool) => val(B &Bits 1p8, bool)
  rule someValue(B, T) => received(B, T) requires T =/=K bool

  syntax Map ::= "atStart" "(" List "," Int "," Map "," Memory ")" [function]
  rule atStart(.List, _, _, _) => .Map
  rule atStart(ListItem(X:Id) Rest, I, Types, R) => atStart(Rest, I +Int 1, Types, R)
    requires Types[X] ==K void
  rule atStart(ListItem(X:Id) Rest, I, Types, R)
    => atStart(Rest, I +Int 1, Types, R)[X <- someLocal({Types[X]}:>Type, 4096 +Int 16 *Int I, R)]
    requires Types[X] =/=K void
  syntax Local ::= "someLocal" "(" Type "," Int "," Memory ")" [function]
  rule someLocal(T, Place, R) => local(T, someValue(leftFor(R, Place, bitsOf(T)), T)) requires isSet(R, Place +Int 15)
  rule someLocal(T, Place, R) => local(T) requires notBool isSet(R, Place +Int 15)

  rule <k> assume(.Exps) => .K ...</k>
  rule <k> assume(E, Es) => assume(Es) ...</k> requires isTrait(E)
  rule <k> assume(E, Es) => test(ordered(E), .K, excluded) ~> assume(Es) ...</k>
    requires notBool isTrait(E) andBool changesNothing(effects(E))
  rule <k> assume(E, _) ~> _ => unspecified("a condition on code that isn't pure") </k>
    requires notBool isTrait(E) andBool notBool changesNothing(effects(E))
  syntax Bool ::= "changesNothing" "(" Effects ")" [function]
  rule changesNothing(effects(_, Written, Calls, _)) => Written ==K .Set andBool notBool Calls
  syntax KItem ::= "excluded"
  rule <k> excluded => undefined("a condition of the rule doesn't hold") ...</k>

  // A pure hole has the same value as long as nothing has changed that it can use.
  rule <k> hole(X, T, I, traits(true, Total, Ignored, _))
        => choose(Total orBool isSet(R, 16 *Int I +Int 15), someValue(leftFor(R, 16 *Int I, bitsOf(T)), T), broken(X)) ...</k>
       <locals> Locals </locals>
       <memory> M </memory>
       <left> R </left>
       <since> since(Before, N) </since>
    requires keys(Locals) -Set Ignored ==K keys(Before) -Set Ignored
     andThenBool (removeAll(Locals, Ignored) ==K removeAll(Before, Ignored) andBool M ==K N)
  rule <k> hole(X, _, _, traits(true, _, Ignored, _)) ~> _
        => unspecified("the value of " +String Id2String(X) +String " after something has changed that it can use") </k>
       <locals> Locals </locals>
       <memory> M </memory>
       <since> since(Before, N) </since>
    requires notBool (keys(Locals) -Set Ignored ==K keys(Before) -Set Ignored
     andThenBool (removeAll(Locals, Ignored) ==K removeAll(Before, Ignored) andBool M ==K N))
  syntax KItem ::= "broken" "(" Id ")"
  rule <k> broken(X) => undefined("what " +String Id2String(X) +String " does") ...</k>

  // Any other hole is a call that sees every variable and can change it.
  rule <k> hole(X, T, I, traits(false, Total, Ignored, Kept))
        => enter(X, I, Ignored, Kept) ~> valueOf(X, T, I, Total) ...</k>
  rule <k> statementsOf(X, I, traits(_, Total, Ignored, Kept), GoesOn)
        => enter(X, I, Ignored, Kept) ~> effectOf(X, I, Total, GoesOn) ...</k>
  syntax KItem ::= "enter" "(" Id "," Int "," Set "," Set ")"
                 | "valueOf" "(" Id "," Type "," Int "," Bool ")"
                 | "effectOf" "(" Id "," Int "," Bool "," Bool ")"
  rule <k> enter(X, _, Ignored, Kept) => remember ...</k>
       <calls> ... .List => ListItem(called(X, seenBy(Variables, Ignored, Locals), M)) </calls>
       <answers> ListItem(answer(_, Written, R)) => .List ... </answers>
       <locals> Locals => changed(Variables, 0, Ignored |Set Kept, Locals, R) </locals>
       <memory> M => after(M, Written, .List) </memory>
       <variables> Variables </variables>
       <left> _ => R </left>
  syntax KItem ::= "remember"
  rule <k> remember => .K ...</k>
       <locals> Locals </locals>
       <memory> M </memory>
       <since> _ => since(Locals, M) </since>
  rule <k> valueOf(X, T, I, Total)
        => choose(Total orBool isSet(R, 16 *Int I +Int 15), someValue(leftFor(R, 16 *Int I, bitsOf(T)), T), broken(X)) ...</k>
       <left> R </left>
  rule <k> effectOf(X, I, Total, GoesOn)
        => choose(Total orBool isSet(R, 16 *Int I +Int 15), .K, broken(X))
           ~> choose(GoesOn orBool isSet(R, 16 *Int I +Int 14), .K, leaves(X, leftFor(R, 16 *Int I, 8))) ...</k>
       <left> R </left>
  // What comes next is up to who runs the code.
  syntax KItem ::= "leaves" "(" Id "," Bits ")"
  rule <k> leaves(_, How) => choose(How ==Bits 0p8, break;, choose(How ==Bits 1p8, continue;, returnedByHole)) ...</k>
  syntax KItem ::= "returnedByHole"
  rule <k> returnedByHole ~> _ => finished("returns", .List) </k>

  // A variable that isn't there, or has no value, is a single bit.
  syntax List ::= "seenBy" "(" List "," Set "," Map ")" [function]
                | "seen" "(" KItem ")"                  [function]
  rule seenBy(.List, _, _) => .List
  rule seenBy(ListItem(ListItem(X:Id)) Rest, Ignored, Locals) => seenBy(ListItem(X) Rest, Ignored, Locals)
  rule seenBy(ListItem(X:Id) Rest, Ignored, Locals) => seenBy(Rest, Ignored, Locals) requires X in Ignored
  rule seenBy(ListItem(X:Id) Rest, Ignored, Locals)
    => seen(Locals[X]) seenBy(Rest, Ignored, Locals) requires notBool X in Ignored andBool X in_keys(Locals)
  rule seenBy(ListItem(X:Id) Rest, Ignored, Locals) => ListItem(0p1) seenBy(Rest, Ignored, Locals)
    requires notBool X in Ignored andBool notBool X in_keys(Locals)
  rule seen(local(_)) => ListItem(1p1)
  rule seen(local(_, val(B, _))) => ListItem(B)
  rule seen(local(T, I:Int)) => ListItem(to(T, I))

  syntax Map ::= "changed" "(" List "," Int "," Set "," Map "," Memory ")" [function]
  rule changed(.List, _, _, Locals, _) => Locals
  rule changed(ListItem(ListItem(X:Id)) Rest, I, Kept, Locals, R) => changed(ListItem(X) Rest, I, Kept, Locals, R)
  rule changed(ListItem(X:Id) Rest, I, Kept, Locals, R) => changed(Rest, I +Int 1, Kept, Locals, R)
    requires X in Kept orBool notBool X in_keys(Locals)
  rule changed(ListItem(X:Id) Rest, I, Kept, Locals, R)
    => changed(Rest, I +Int 1, Kept,
               Locals[X <- someLocal(typeOfLocal(Locals[X]), 4096 +Int 16 *Int I, R)], R)
    requires notBool X in Kept andBool X in_keys(Locals)

  // How a piece of code ends. What it does next is a call as well, which sees what is left.
  syntax KItem ::= "finished" "(" KItem "," List ")"
  rule <k> V:Value ~> endOfFragment => finished(kindOfResult(V), ListItem(resultOf(V)) aliveAfter(Variables, Locals)) </k>
       <locals> Locals </locals>
       <variables> Variables </variables>
  rule <k> nothing ~> endOfFragment => endOfFragment </k>
  rule <k> endOfFragment => finished("goes on", aliveAfter(Variables, Locals)) </k>
       <locals> Locals </locals>
       <variables> Variables </variables>
  rule <k> (break;) ~> endOfFragment => finished("breaks", aliveAfter(Variables, Locals)) </k>
       <locals> Locals </locals>
       <variables> Variables </variables>
  rule <k> (continue;) ~> endOfFragment => finished("continues", aliveAfter(Variables, Locals)) </k>
       <locals> Locals </locals>
       <variables> Variables </variables>
  rule <k> return; ~> _ => finished("returns", .List) </k> <result> anything </result>
  rule <k> leave(V:Value) ~> _ => finished(kindOfResult(V), ListItem(resultOf(V))) </k>
       <result> anything </result>
  rule <k> finished(How, Values) => returned </k>
       <calls> ... .List => ListItem(called(How, Values, M)) </calls>
       <memory> M </memory>

  // Operands become wider before anything is done with them, so only the wider type matters.
  syntax KItem ::= "kindOfResult" "(" Value ")" [function]
  syntax Bits ::= "resultOf" "(" Value ")"      [function]
  rule kindOfResult(V) => promoted(typeOf(V))
  rule resultOf(V) => to(promoted(typeOf(V)), V)

  // A plain number takes the type that is wanted where it stands, which isn't known here.
  rule <k> _:Int ~> endOfFragment => unspecified("the type of a number, so write it with a cast") ...</k>
    requires says(narrowOperands) ==String "refused" [priority(40)]

  // What an input means, for people: what each variable has at the start, and what the code in each
  // hole gives. Code that isn't pure can give something else each time, so those are by the number
  // of the call.
  syntax Map ::= "ruleInput" "(" Function "," Function "," Input "," List ")" [function, symbol(ruleInput)]
               | "pureHoles" "(" List "," Memory ")"            [function]
               | "holesCalled" "(" List "," Int "," List "," List ")" [function]
  rule ruleInput(fragment(A, Variables, Types, _), fragment(B, _, _, _), input(_, _, Answers, R), Calls)
    => pureHoles(partsOf(both(A, B), "codeHole"), R)
       holesCalled(Calls, 1, Answers, partsOf(both(A, B), "codeHole"))
       plainAll(keys_list(atStart(Variables, 0, Types, R)), atStart(Variables, 0, Types, R))
  rule pureHoles(.List, _) => .Map
  rule pureHoles(ListItem(hole(X, T, I, traits(true, Total, _, _))) Rest, R)
    => pureHoles(Rest, R)[X <- given(Total, I, T, R)]
  rule pureHoles(ListItem(hole(_, _, _, traits(false, _, _, _))) Rest, R) => pureHoles(Rest, R)
  rule holesCalled(.List, _, _, _) => .Map
  rule holesCalled(ListItem(called(X:Id, _, _)) Calls, N, ListItem(answer(_, _, R)) Answers, Holes)
    => givenBy(X, N, R, Holes) holesCalled(Calls, N +Int 1, Answers, Holes)
  rule holesCalled(ListItem(_) Calls, N, ListItem(_) Answers, Holes) => holesCalled(Calls, N +Int 1, Answers, Holes) [owise]
  rule holesCalled(_, _, .List, _) => .Map [owise]
  syntax KItem ::= Id "at" "call" Int
  syntax Map ::= "givenBy" "(" Id "," Int "," Memory "," List ")" [function]
  rule givenBy(_, _, _, .List) => .Map
  rule givenBy(X, N, R, ListItem(hole(X, T, I, traits(_, Total, _, _))) _) => (X at call N) |-> given(Total, I, T, R)
  rule givenBy(X, N, R, ListItem(hole(Y, _, _, _)) Rest) => givenBy(X, N, R, Rest) requires X =/=K Y
  syntax KItem ::= "given" "(" Bool "," Int "," Type "," Memory ")" [function]
                 | "plain" "(" KItem ")"                            [function]
                 | "undefinedValue"
  rule given(Total, I, T, R) => plain(someValue(leftFor(R, 16 *Int I, bitsOf(T)), T))
    requires Total orBool isSet(R, 16 *Int I +Int 15)
  rule given(Total, I, _, R) => undefinedValue requires notBool (Total orBool isSet(R, 16 *Int I +Int 15))
  rule plain(val(B, bool)) => B ==Bits 1p8
  rule plain(val(B, T)) => number(B, T) requires isInteger(T)
  rule plain(local(_, V)) => plain(V)
  rule plain(local(_)) => undefinedValue
  rule plain(V) => V [owise]
  syntax Map ::= "plainAll" "(" List "," Map ")" [function]
  rule plainAll(.List, _) => .Map
  rule plainAll(ListItem(X) Rest, Values) => plainAll(Rest, Values)[X <- plain(Values[X])]

  syntax List ::= "aliveAfter" "(" List "," Map ")" [function]
  rule aliveAfter(.List, _) => .List
  rule aliveAfter(ListItem(X:Id) Rest, Locals) => seenBy(ListItem(X), .Set, Locals) aliveAfter(Rest, Locals)
  rule aliveAfter(ListItem(ListItem(_)) Rest, Locals) => aliveAfter(Rest, Locals)
endmodule
