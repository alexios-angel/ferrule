// What the conversions and the operators of the tree give. Where the languages differ, `says(…)` asks
// the table in `languages.k`.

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
  rule isKnown(uint8)  => says(unsignedTypes) ==String "all"
  rule isKnown(uint32) => says(unsignedTypes) ==String "all"
  rule isKnown(uint64) => says(unsignedTypes) ==String "all"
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
              orBool (kind(T) ==String "bool" andBool says(booleanToNumber) ==String "yes"))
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
     andBool (isInteger(U) orBool (kind(U) ==String "bool" andBool says(booleanToNumber) ==String "yes"))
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

  rule toInteger(B, T) => val(bits(float2int(B), bitsOf(T)), T)
    requires isFinite(B) andThenBool fits(float2int(B), T)
  rule toInteger(B, T) => tooLarge(B, T) requires notBool (isFinite(B) andThenBool fits(float2int(B), T))
  syntax Outcome ::= "tooLarge" "(" Bits "," Type ")" [function]
  rule tooLarge(_, _) => undefined("a conversion of a float to an integer that can't hold it")
    requires says(floatTooLarge) ==String "undefined"
  rule tooLarge(B, T) => val(nearest(B, T), T)
    requires says(floatTooLarge) ==String "nearest"
      orBool (says(floatTooLarge) ==String "nearest int" andBool 32 <=Int bitsOf(T))
  rule tooLarge(B, T) => val(truncate(nearest(B, int32), bitsOf(T)), T)
    requires says(floatTooLarge) ==String "nearest int" andBool bitsOf(T) <Int 32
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
              orBool (group(O) ==String "comparison" andBool says(booleansInOrder) ==String "yes"))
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

  // The number of bits can have any integer type. Where a shift by too many isn't defined, one by a
  // negative number is not either, because it is read as a large one.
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
     andBool (says(negativeUnsigned) ==String "yes" orBool kind(T) ==String "signed")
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
