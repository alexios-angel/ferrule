// A small syntax tree for C, C++, Rust, Java and JavaScript, in four files. `tree-syntax.k` says what a
// program looks like, `tree-values.k` what conversions and operators give, and `tree-programs.k` how
// programs run. What differs between the languages is in the table in `languages.k`.
//
// This file is about rewrite rules. The code in a hole is like a call of an unknown function, which can
// use and change the memory and every variable of the rule. What it does may only depend on those.
requires "observe.k"
requires "languages.k"
requires "tree-programs.k"
requires "tree-values.k"
requires "tree-syntax.k"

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
  rule numberTypes => known(ListItem(int32) ListItem(uint32) ListItem(int64) ListItem(uint64)
                            ListItem(int8) ListItem(uint8) ListItem(int16) ListItem(uint16)
                            ListItem(bool) ListItem(float32) ListItem(float64))
    requires language =/=String "javascript"
  syntax List ::= "known" "(" List ")" [function]
  rule known(.List) => .List
  rule known(ListItem(T:Type) Rest) => ListItem(T) known(Rest) requires isKnown(T)
  rule known(ListItem(T:Type) Rest) => known(Rest) requires notBool isKnown(T)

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
