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

  syntax Type ::= "int8"    [symbol(int8)]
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

module TREE
  imports TREE-VALUES
  imports SET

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

  // Loops. `turn` tests the condition, and the last argument is what comes after each round.
  syntax KItem ::= "turn" "(" Exp "," Stmt "," K ")"
                 | "endOfLoop" "(" Set ")"
                 | "endOfRound" "(" Set ")"
  rule <k> while (E) S => turn(E, S, .K) ~> endOfLoop(keys(Locals)) ...</k> <locals> Locals </locals>
  rule <k> do S while (E); => S ~> endOfRound(keys(Locals)) ~> turn(E, S, .K) ~> endOfLoop(keys(Locals)) ...</k>
       <locals> Locals </locals>
  rule <k> for (First E; Step) S => First ~> turn(E, S, Step;) ~> endOfLoop(keys(Locals)) ...</k>
       <locals> Locals </locals>
  rule <k> turn(E, S, Step)
        => test(ordered(E), S ~> endOfRound(keys(Locals)) ~> Step ~> turn(E, S, Step), .K) ...</k>
       <locals> Locals </locals>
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
  rule <k> leave(V:Value) ~> _ => sent(V, T) ~> leaving </k> <result> T </result>
  syntax KItem ::= "leaving"
  rule <k> val(B, _) ~> leaving => returned(B) </k>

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
