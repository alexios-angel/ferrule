// How programs in the tree run: their statements, their variables, the order of their expressions, and
// the functions that they call.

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
  rule <k> ! E:Exp => test(E, truth(false), truth(true)) ...</k> requires says(notInverts) ==String "no"
  rule <k> ! E:Exp => E ~> opposite ...</k> requires says(notInverts) ==String "yes"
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
