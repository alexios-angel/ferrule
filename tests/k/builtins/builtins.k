// A definition of our own that imports K's built-in modules. record.py applies each of their
// operations to edge values, in a process of its own.
//
// K compiles an operation on machine integers only for the widths that a rule uses, and it mixes up
// two widths if only the result tells them apart. So each width has a module, which K compiles by
// itself. These rules are never applied. They are short because K's parser needs too much memory
// for a long one.

module BUILTINS-SYNTAX
  imports DOMAINS-SYNTAX
  imports MINT-SYNTAX
  syntax MInt{8}
  syntax MInt{32}
  syntax MInt{64}
  syntax MInt{256}
endmodule

module USES
  imports BUILTINS-SYNTAX
  imports BYTES
  imports COLLECTIONS
  imports DOMAINS
  imports MINT
  syntax KItem ::= use8(MInt{8}, MInt{8}) | from8(Int)
  syntax KItem ::= use32(MInt{32}, MInt{32}) | from32(Int)
  syntax KItem ::= use64(MInt{64}, MInt{64}) | from64(Int)
  syntax KItem ::= bytes64(Bytes, MInt{64}, MInt{64}) | items64(List, MInt{64})
  syntax KItem ::= use256(MInt{256}, MInt{256}) | from256(Int)
  syntax KItem ::= bytes256(Bytes, MInt{256}, MInt{256}) | items256(List, MInt{256})
endmodule

module WIDTH-8
  imports USES
  imports BYTES
  imports COLLECTIONS
  imports DOMAINS
  imports MINT
  rule use8(A:MInt{8}, B:MInt{8}) => A +MInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A -MInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A *MInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A /sMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A /uMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A %sMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A %uMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A <<MInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A >>aMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A >>lMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A &MInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A |MInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A xorMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A <sMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A <=sMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A >sMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A >=sMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A <uMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A <=uMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A >uMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A >=uMInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A ==MInt B
  rule use8(A:MInt{8}, B:MInt{8}) => A =/=MInt B
  rule use8(A:MInt{8}, B:MInt{8}) => sMaxMInt(A, B)
  rule use8(A:MInt{8}, B:MInt{8}) => sMinMInt(A, B)
  rule use8(A:MInt{8}, B:MInt{8}) => uMaxMInt(A, B)
  rule use8(A:MInt{8}, B:MInt{8}) => uMinMInt(A, B)
  rule use8(A:MInt{8}, _) => ~MInt A
  rule use8(A:MInt{8}, _) => --MInt A
  rule use8(A:MInt{8}, _) => MInt2Signed(A)
  rule use8(A:MInt{8}, _) => MInt2Unsigned(A)
  rule from8(I:Int) => Int2MInt(I)::MInt{8}
  rule use32(A:MInt{32}, _) => roundMInt(A)::MInt{8}
  rule use32(A:MInt{32}, _) => signExtendMInt(A)::MInt{8}
  rule use64(A:MInt{64}, _) => roundMInt(A)::MInt{8}
  rule use64(A:MInt{64}, _) => signExtendMInt(A)::MInt{8}
  rule use256(A:MInt{256}, _) => roundMInt(A)::MInt{8}
  rule use256(A:MInt{256}, _) => signExtendMInt(A)::MInt{8}
endmodule

module WIDTH-32
  imports USES
  imports BYTES
  imports COLLECTIONS
  imports DOMAINS
  imports MINT
  rule use32(A:MInt{32}, B:MInt{32}) => A +MInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A -MInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A *MInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A /sMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A /uMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A %sMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A %uMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A <<MInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A >>aMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A >>lMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A &MInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A |MInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A xorMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A <sMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A <=sMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A >sMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A >=sMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A <uMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A <=uMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A >uMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A >=uMInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A ==MInt B
  rule use32(A:MInt{32}, B:MInt{32}) => A =/=MInt B
  rule use32(A:MInt{32}, B:MInt{32}) => sMaxMInt(A, B)
  rule use32(A:MInt{32}, B:MInt{32}) => sMinMInt(A, B)
  rule use32(A:MInt{32}, B:MInt{32}) => uMaxMInt(A, B)
  rule use32(A:MInt{32}, B:MInt{32}) => uMinMInt(A, B)
  rule use32(A:MInt{32}, _) => ~MInt A
  rule use32(A:MInt{32}, _) => --MInt A
  rule use32(A:MInt{32}, _) => MInt2Signed(A)
  rule use32(A:MInt{32}, _) => MInt2Unsigned(A)
  rule from32(I:Int) => Int2MInt(I)::MInt{32}
  rule use8(A:MInt{8}, _) => roundMInt(A)::MInt{32}
  rule use8(A:MInt{8}, _) => signExtendMInt(A)::MInt{32}
  rule use64(A:MInt{64}, _) => roundMInt(A)::MInt{32}
  rule use64(A:MInt{64}, _) => signExtendMInt(A)::MInt{32}
  rule use256(A:MInt{256}, _) => roundMInt(A)::MInt{32}
  rule use256(A:MInt{256}, _) => signExtendMInt(A)::MInt{32}
endmodule

module WIDTH-64
  imports USES
  imports BYTES
  imports COLLECTIONS
  imports DOMAINS
  imports MINT
  rule use64(A:MInt{64}, B:MInt{64}) => A +MInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A -MInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A *MInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A /sMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A /uMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A %sMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A %uMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A <<MInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A >>aMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A >>lMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A &MInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A |MInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A xorMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A <sMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A <=sMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A >sMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A >=sMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A <uMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A <=uMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A >uMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A >=uMInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A ==MInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A =/=MInt B
  rule use64(A:MInt{64}, B:MInt{64}) => A ^MInt B
  rule use64(A:MInt{64}, B:MInt{64}) => sMaxMInt(A, B)
  rule use64(A:MInt{64}, B:MInt{64}) => sMinMInt(A, B)
  rule use64(A:MInt{64}, B:MInt{64}) => uMaxMInt(A, B)
  rule use64(A:MInt{64}, B:MInt{64}) => uMinMInt(A, B)
  rule use64(A:MInt{64}, _) => ~MInt A
  rule use64(A:MInt{64}, _) => --MInt A
  rule use64(A:MInt{64}, _) => MInt2Signed(A)
  rule use64(A:MInt{64}, _) => MInt2Unsigned(A)
  rule from64(I:Int) => Int2MInt(I)::MInt{64}
  rule use8(A:MInt{8}, _) => roundMInt(A)::MInt{64}
  rule use8(A:MInt{8}, _) => signExtendMInt(A)::MInt{64}
  rule use32(A:MInt{32}, _) => roundMInt(A)::MInt{64}
  rule use32(A:MInt{32}, _) => signExtendMInt(A)::MInt{64}
  rule use256(A:MInt{256}, _) => roundMInt(A)::MInt{64}
  rule use256(A:MInt{256}, _) => signExtendMInt(A)::MInt{64}
  rule bytes64(C:Bytes, _, _) => lengthBytes(C)::MInt{64}
  rule bytes64(C:Bytes, A:MInt{64}, _) => (C[A])::MInt{64}
  rule bytes64(C:Bytes, A:MInt{64}, B:MInt{64}) => C[A <- B]
  rule bytes64(C:Bytes, A:MInt{64}, B:MInt{64}) => substrBytes(C, A, B)
  rule bytes64(C:Bytes, A:MInt{64}, B:MInt{64}) => padLeftBytes(C, A, B)
  rule bytes64(C:Bytes, A:MInt{64}, B:MInt{64}) => padRightBytes(C, A, B)
  rule bytes64(C:Bytes, A:MInt{64}, _) => replaceAtBytes(C, A, C)
  rule items64(L:List, A:MInt{64}) => L[A]
endmodule

module WIDTH-256
  imports USES
  imports BYTES
  imports COLLECTIONS
  imports DOMAINS
  imports MINT
  rule use256(A:MInt{256}, B:MInt{256}) => A +MInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A -MInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A *MInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A /sMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A /uMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A %sMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A %uMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A <<MInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A >>aMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A >>lMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A &MInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A |MInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A xorMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A <sMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A <=sMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A >sMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A >=sMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A <uMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A <=uMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A >uMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A >=uMInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A ==MInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A =/=MInt B
  rule use256(A:MInt{256}, B:MInt{256}) => A ^MInt B
  rule use256(A:MInt{256}, B:MInt{256}) => sMaxMInt(A, B)
  rule use256(A:MInt{256}, B:MInt{256}) => sMinMInt(A, B)
  rule use256(A:MInt{256}, B:MInt{256}) => uMaxMInt(A, B)
  rule use256(A:MInt{256}, B:MInt{256}) => uMinMInt(A, B)
  rule use256(A:MInt{256}, _) => ~MInt A
  rule use256(A:MInt{256}, _) => --MInt A
  rule use256(A:MInt{256}, _) => MInt2Signed(A)
  rule use256(A:MInt{256}, _) => MInt2Unsigned(A)
  rule from256(I:Int) => Int2MInt(I)::MInt{256}
  rule use8(A:MInt{8}, _) => roundMInt(A)::MInt{256}
  rule use8(A:MInt{8}, _) => signExtendMInt(A)::MInt{256}
  rule use32(A:MInt{32}, _) => roundMInt(A)::MInt{256}
  rule use32(A:MInt{32}, _) => signExtendMInt(A)::MInt{256}
  rule use64(A:MInt{64}, _) => roundMInt(A)::MInt{256}
  rule use64(A:MInt{64}, _) => signExtendMInt(A)::MInt{256}
  rule bytes256(C:Bytes, _, _) => lengthBytes(C)::MInt{256}
  rule bytes256(C:Bytes, A:MInt{256}, _) => (C[A])::MInt{256}
  rule bytes256(C:Bytes, A:MInt{256}, B:MInt{256}) => C[A <- B]
  rule bytes256(C:Bytes, A:MInt{256}, B:MInt{256}) => substrBytes(C, A, B)
  rule bytes256(C:Bytes, A:MInt{256}, B:MInt{256}) => padLeftBytes(C, A, B)
  rule bytes256(C:Bytes, A:MInt{256}, B:MInt{256}) => padRightBytes(C, A, B)
  rule bytes256(C:Bytes, A:MInt{256}, _) => replaceAtBytes(C, A, C)
  rule items256(L:List, A:MInt{256}) => L[A]
  rule use256(A:MInt{256}, _) => MInt2Bytes(A)
endmodule

module BUILTINS
  imports WIDTH-8
  imports WIDTH-32
  imports WIDTH-64
  imports WIDTH-256
endmodule
