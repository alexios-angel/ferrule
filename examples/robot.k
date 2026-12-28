// A robot on a line. Its programs are steps such as: go 3; turn; go 1

module ROBOT-SYNTAX
  imports INT-SYNTAX

  syntax Step  ::= "go" Int | "turn"
  syntax Steps ::= List{Step, ";"}
endmodule

module ROBOT
  imports ROBOT-SYNTAX
  imports INT

  // The steps that are left, where the robot stands, and which way it looks: 1 is right, -1 is left.
  configuration <k> $PGM:Steps </k> <at> 0 </at> <facing> 1 </facing>

  rule <k> go N ; Rest => Rest </k> <at> X => X +Int N *Int D </at> <facing> D </facing>
  rule <k> turn ; Rest => Rest </k> <facing> D => 0 -Int D </facing>

  // There and back again: it ends where it began, for every distance and every place.
  claim <k> go N ; turn ; go N ; turn ; .Steps => .Steps </k> <at> X </at> <facing> D </facing>
    requires D ==Int 1 orBool D ==Int -1
endmodule
