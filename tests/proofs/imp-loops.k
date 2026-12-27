// What some IMP programs do for every input. `ferrule prove` reads this file.
requires "../k/imp/imp.k"

module IMP-LOOPS
  imports IMP

  // One round of the loop leads back to this claim, with N - 1 and S + N.
  claim [sum-loop]:
        <k> while (! (n <= 0)) { sum = sum + n; n = n + -1; } => .K ...</k>
        <state>
          n |-> (N:Int => 0)
          sum |-> (S:Int => S +Int (N +Int 1) *Int N /Int 2)
        </state>
    requires N >=Int 0

  claim [sum]:
        <k> int n, sum; n = N:Int; sum = 0; while (! (n <= 0)) { sum = sum + n; n = n + -1; }
         => .K </k>
        <state> .Map => n |-> 0 sum |-> (N +Int 1) *Int N /Int 2 </state>
    requires N >=Int 0

  claim [larger]:
        <k> if (A:Int <= B:Int) { n = B; } else { n = A; } => .K ...</k>
        <state> n |-> (_ => ?C:Int) </state>
    ensures ?C >=Int A andBool ?C >=Int B andBool (?C ==Int A orBool ?C ==Int B)

  // It never ends, so it never ends in a wrong way.
  claim [endless]:
        <k> while (true) { n = n + 1; } => .K ...</k>
        <state> n |-> (_:Int => ?_:Int) </state>
    ensures false
endmodule
