// A definition of our own for what the three languages from K's tests don't use. Each command is
// about one feature.

module FEATURES-SYNTAX
  imports DOMAINS-SYNTAX

  syntax lexical Digits = r"[0-9][0-9_]*"
  syntax Money ::= r"\\${Digits}" [token]
  syntax Word ::= r"@[a-z]+" [token, prec(3)] | "@special" [token]

  syntax Exp ::= Int | Bool | String | Id | Money | Word
               | "twice" "(" Exp ")"             [strict]
               | "late" "(" Exp "," Exp ")"      [seqstrict(2, 1)]
               | "some" "(" Exp "," Exp "," Exp ")" [strict(1, 3)]
               | place(first: Exp, second: Exp)  [symbol(placed), strict(2)]
               | "fact" "(" Int ")"
               | "mark" "(" Exp ")"
               | "(" Exp ")"                     [bracket]
               > "-" Exp                         [strict]
               > left:
                 Exp "*" Exp                     [seqstrict]
               | Exp "/" Exp                     [seqstrict]
               > right:
                 Exp "^" Exp                     [seqstrict]
               > left:
                 Exp "+" Exp                     [strict]
               | Exp "-" Exp                     [strict]
               > non-assoc:
                 Exp "<" Exp                     [seqstrict]
               | Exp "==" Exp                    [seqstrict]
  syntax Exp ::= inc(Exp)                        [macro]
               | "unless" Exp "then" Exp "else" Exp [macro]
               | "if" Exp "then" Exp "else" Exp  [strict(1)]
               | "tuple" "(" Exps ")"            [strict]

  syntax Exps ::= List{Exp, ","}                 [seqstrict, overload(exps)]
  syntax Names ::= List{Id, ""}
  syntax Path ::= NeList{Id, "."}

  syntax Cmd ::= "show" Exp ";"                  [strict]
               | "names" Names ";"
               | "path" Path ";"
               | "fresh" ";"
               | "open" Int ";" | "write" Int ";" | "shut" ";"
               | "push" Int ";" | "pop" ";" | "drop" Int ";"
               | "swap" ";"
               | "alias" Exp ";"
               | "bytes" Int ";"
               | "nothing" ";"                   [prefer]
               | Id ";"
               | "both" Exp ";"
  syntax Pgm ::= Cmd | Cmd Pgm
endmodule

module FEATURES
  imports FEATURES-SYNTAX
  imports DOMAINS
  imports BYTES

  syntax Val ::= Int | Bool | String | "<" Vals ">"
  syntax Exp ::= Val
  syntax Vals ::= List{Val, ","}                 [overload(exps)]
  syntax Exps ::= Vals
  syntax KResult ::= Val | Vals

  configuration
    <all>
      <k color="green"> $PGM:Pgm </k>
      <log> .List </log>
      <files>
        <file multiplicity="?"> <name> 0 </name> <text> .K </text> </file>
      </files>
      <stack> <item multiplicity="*" type="List"> 0 </item> </stack>
      <bag> <one multiplicity="*" type="Set"> 0 </one> </bag>
      <pair> <left> 1 </left> <right> 2 </right> </pair>
    </all>

  rule C:Cmd P:Pgm => C ~> P                     [label(split)]

  // Strictness, and which argument comes first.
  rule <k> show V:Val; => .K ...</k> <log>... .List => ListItem(V) </log>
  // What waits for the result is a sequence, not one item.
  syntax KItem ::= "then" "(" Exp "," K ")"      [strict(1)]
  rule <k> both E; => then(E, show E; ~> show 0;) ...</k>
  rule <k> then(_:Val, Next) => Next ...</k>
  rule twice(I:Int) => 2 *Int I
  rule late(A:Int, B:Int) => A -Int B
  rule <k> some(A:Int, _, B:Int) => A +Int B ...</k> <log>... .List => ListItem(A) </log>
  rule place(E, V:Val) => E + V
  rule - I:Int => 0 -Int I
  rule A * B => A *Int B
  rule [divide]: A / B => A /Int B requires B =/=Int 0
  rule A ^ B => A ^Int B requires B >=Int 0
  rule A + B => A +Int B
  rule A:String + B:String => A +String B
  rule A - B => A -Int B
  rule A < B => A <Int B
  rule A:Val == B:Val => A ==K B
  rule if true then E else _ => E
  rule if false then _ else E => E

  // Macros are replaced in rules and in programs.
  rule inc(E) => E + 1
  rule unless C then A else B => if C then B else A
  rule @special => inc(41)

  // Functions: priorities, `owise`, several results of one test, and a rule on any sort.
  syntax Int ::= product(Int)                    [function]
               | grade(Int)                      [function, total]
               | len(Names)                      [function, total]
               | deep(Path)                      [function, total]
  rule product(I:Int) => I *Int product(I -Int 1) requires I >Int 0
  rule product(0) => 1
  rule grade(I) => 1 requires I >Int 90          [priority(20)]
  rule grade(I) => 2 requires I >Int 50
  rule grade(_) => 3                             [owise]
  rule len(.Names) => 0
  rule len(_ Rest) => 1 +Int len(Rest)
  rule deep(_ . Rest) => 1 +Int deep(Rest)
  rule deep(_)        => 0                       [owise]
  rule mark(V:Val) => #if isInt(V) #then grade({V}:>Int) #else -1 #fi
  rule fact(I) => product(I)

  // An evaluation context that leads to something else.
  syntax Exp ::= ask(Exp)
  syntax KItem ::= "asked" "(" Exp ")"
  context - (HOLE => ask(HOLE)) requires false
  context mark(HOLE)
  rule ask(E) => E

  rule tuple(Vs:Vals) => < Vs >

  rule <k> names Ns; => .K ...</k> <log>... .List => ListItem(len(Ns)) </log>
  rule <k> path P; => .K ...</k> <log>... .List => ListItem(deep(P)) </log>
  rule <k> fresh; => .K ...</k> <log>... .List => ListItem(!_A:Int) ListItem(!_B:Int) </log>

  // A cell that is there or not, several cells of a kind, and cells named by a variable.
  rule <k> open I:Int; => .K ...</k>
       <files> .Bag => <file>... <name> I </name> ...</file> </files>
  rule <k> write I:Int; => .K ...</k> <text> T:K => (I ~> T) </text>
  rule <k> shut; => .K ...</k> <log>... .List => ListItem(I) </log>
       (<file>... <name> I </name> ...</file> => .Bag)
  rule <k> push I:Int; => .K ...</k> <stack> (.Bag => <item> I </item>) ... </stack>
       <bag>... (.Bag => <one> I </one>) ...</bag>
  rule <k> pop; => .K ...</k> <stack> (<item> I </item> => .Bag) ... </stack>
       <log>... .List => ListItem(I) </log>
  rule <k> drop I:Int; => .K ...</k> <bag>... (<one> I </one> => .Bag) ...</bag>
  rule <k> swap; => .K ...</k> <left> A => B </left> <right> B => A </right>

  // The same term under a name, and rules in the middle of a computation.
  syntax KItem ::= hold(K) | "end"
  rule <k> alias ((_ + _) #as E); => hold(E) ~> end ...</k>
  rule hold(E:Exp) ~> end => show E;

  rule <k> bytes I:Int; => .K ...</k>
       <log>... .List => ListItem(Int2Bytes(2, I, BE) +Bytes b"\x00!") </log>
  rule <k> nothing; => .K ...</k> <pair> P </pair> <log>... .List => ListItem(kept(<pair> P </pair>)) </log>
  syntax KItem ::= kept(PairCell)
  rule X:Id; => show Id2String(X);
endmodule
