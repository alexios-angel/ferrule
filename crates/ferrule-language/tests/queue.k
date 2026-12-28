// A list that keeps getting longer and shorter at both of its ends. Which rule comes next depends on
// a number that looks random, and so does whether the list has enough items for it.
module QUEUE-SYNTAX
  imports INT-SYNTAX

  syntax Program ::= Int "rounds" "from" Int
endmodule

module QUEUE
  imports QUEUE-SYNTAX
  imports BOOL
  imports INT
  imports LIST
  imports STRING

  configuration
    <k> $PGM:Program </k>
    <number> 1 </number>
    <queue> .List </queue>
    <other> .List </other>
    <sum> 0 </sum>

  syntax KItem ::= turn(Int) | rounds(Int)
                 | "addAtEnd" | "takeFromFront" | "addAtFront" | "takeFromEnd" | "add" | "cut"

  rule <k> N rounds from S => rounds(N) </k> <number> _ => S </number>
  rule <k> rounds(N) => turn(S modInt 16) ~> rounds(N -Int 1) ...</k>
       <number> S => (S *Int 16807 +Int 5) modInt 2147483647 </number>
    requires N >Int 0

  // Something is added at the front, at the end, or on both sides.
  rule <k> turn(0) => .K ...</k> <queue> .List => ListItem(T) ...</queue> <sum> T </sum>
  rule <k> turn(1) => .K ...</k>
       <queue>... .List => ListItem("text") ListItem(T) </queue>
       <sum> T </sum>
  rule <k> turn(2) => .K ...</k>
       <queue> Q => ListItem("word") Q ListItem(T) </queue>
       <sum> T </sum>

  // Something is taken from the front, from the end, or from both sides.
  rule <k> turn(3) => .K ...</k>
       <queue> (ListItem(A:Int) => .List) ListItem(_) (ListItem(B:Int) => ListItem(A)) ...</queue>
       <sum> T => (3 *Int T +Int A -Int B) modInt 1009 </sum>
  rule <k> turn(4) => .K ...</k>
       <queue>... ListItem(A:Int) (ListItem(B:Int) => .List) </queue>
       <sum> T => (T -Int 2 *Int A +Int B) modInt 1009 </sum>
  rule <k> turn(5) => .K ...</k>
       <queue> (ListItem(A:Int) => .List) _:List (ListItem(B:Int) => .List) </queue>
       <sum> T => (T *Int A +Int B) modInt 1009 </sum>
  rule <k> turn(6) => .K ...</k> <queue> (ListItem(_) ListItem(_) => .List) ...</queue>
  rule <k> turn(7) => .K ...</k>
       <queue> (ListItem("word") => .List) ...</queue>
       <sum> T => T +Int 1 </sum>

  // Two lists that aren't known are put together, or the size decides.
  rule <k> turn(8) => .K ...</k> <queue> Q => Q Q </queue> requires size(Q) <Int 3
  rule <k> turn(9) => .K ...</k> <queue> Q => range(Q, 1, 1) </queue> requires size(Q) >Int 4
  rule <k> turn(10) => .K ...</k>
       <queue> Q => .List </queue>
       <sum> T => T +Int size(Q) </sum>
    requires size(Q) >Int 9

  // The items that are taken may be those that were just added.
  rule <k> turn(11) => addAtEnd ~> takeFromFront ...</k>
  rule <k> addAtEnd => .K ...</k>
       <queue>... .List => ListItem(T) ListItem(T +Int 1) </queue>
       <sum> T </sum>
  rule <k> takeFromFront => .K ...</k>
       <queue> (ListItem(_) ListItem(_) ListItem(A:Int) => .List) ...</queue>
       <sum> T => (T +Int 5 *Int A) modInt 1009 </sum>
  rule takeFromFront => .K [owise]
  rule <k> turn(12) => addAtFront ~> takeFromEnd ...</k>
  rule <k> addAtFront => .K ...</k>
       <queue> .List => ListItem(T) ListItem(T +Int 1) ...</queue>
       <sum> T </sum>
  rule <k> takeFromEnd => .K ...</k>
       <queue>... (ListItem(A:Int) ListItem(_) ListItem(_) => .List) </queue>
       <sum> T => (T +Int 7 *Int A) modInt 1009 </sum>
  rule takeFromEnd => .K [owise]

  // The same with another list, whose length nobody else asks for.
  rule <k> turn(13) => add ~> cut ...</k>
  rule <k> add => .K ...</k>
       <other>... .List => ListItem(T) ListItem(T +Int 1) </other>
       <sum> T </sum>
  rule <k> cut => .K ...</k> <other> Q => range(Q, 2, 0) </other>
  rule <k> turn(14) => .K ...</k>
       <other> Q => .List </other>
       <sum> T => (3 *Int T +Int size(Q)) modInt 1009 </sum>
  rule <k> turn(15) => .K ...</k> <other> _ => ListItem(T) </other> <sum> T </sum>

  rule turn(_) => .K [owise]
endmodule
