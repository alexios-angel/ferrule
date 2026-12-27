// The modules that K brings along, as far as Ferrule supports them. Definitions import them by
// these names, so the names of modules, sorts and operations are K's. The table of built-in
// operations does the work behind each `hook`.

module BASIC-K
endmodule

module SORT-K
endmodule

module BOOL-SYNTAX
  syntax Bool [hook(BOOL.Bool)]
  syntax Bool ::= "true" [token] | "false" [token]
endmodule

module BOOL
  imports BOOL-SYNTAX
  syntax Bool ::= "notBool" Bool        [function, total, symbol(notBool_), hook(BOOL.not), group(boolOperation)]
                > Bool "andBool" Bool     [function, total, symbol(_andBool_), left, hook(BOOL.and), group(boolOperation)]
                | Bool "andThenBool" Bool [function, total, symbol(_andThenBool_), left, hook(BOOL.andThen), group(boolOperation)]
                | Bool "xorBool" Bool     [function, total, symbol(_xorBool_), left, hook(BOOL.xor), group(boolOperation)]
                | Bool "orBool" Bool      [function, total, symbol(_orBool_), left, hook(BOOL.or), group(boolOperation)]
                | Bool "orElseBool" Bool  [function, total, symbol(_orElseBool_), left, hook(BOOL.orElse), group(boolOperation)]
                | Bool "impliesBool" Bool [function, total, symbol(_impliesBool_), left, hook(BOOL.implies), group(boolOperation)]
                > left:
                  Bool "==Bool" Bool      [function, total, symbol(_==Bool_), left, hook(BOOL.eq), group(boolOperation)]
                | Bool "=/=Bool" Bool     [function, total, symbol(_=/=Bool_), left, hook(BOOL.ne), group(boolOperation)]
endmodule

// For programs: `n+1` is a sum there, and the language says itself what `-1` is.
module UNSIGNED-INT-SYNTAX
  syntax Int [hook(INT.Int)]
  syntax Int ::= r"[0-9]+" [prefer, token, prec(2)]
endmodule

module INT-SYNTAX
  imports UNSIGNED-INT-SYNTAX
  syntax Int ::= r"[\\+\\-]?[0-9]+" [prefer, token, prec(2)]
endmodule

module INT-COMMON
  imports INT-SYNTAX
  imports BOOL
  syntax Int ::= "~Int" Int         [function, total, symbol(~Int_), hook(INT.not)]
               > left:
                 Int "^Int" Int     [function, symbol(_^Int_), left, hook(INT.pow)]
               | Int "^%Int" Int Int [function, symbol(_^%Int__), left, hook(INT.powmod)]
               > left:
                 Int "*Int" Int     [function, total, symbol(_*Int_), left, comm, hook(INT.mul)]
               | Int "/Int" Int     [function, symbol(_/Int_), left, hook(INT.tdiv)]
               | Int "%Int" Int     [function, symbol(_%Int_), left, hook(INT.tmod)]
               | Int "divInt" Int   [function, symbol(_divInt_), left, hook(INT.ediv)]
               | Int "modInt" Int   [function, symbol(_modInt_), left, hook(INT.emod)]
               > left:
                 Int "+Int" Int     [function, total, symbol(_+Int_), left, comm, hook(INT.add)]
               | Int "-Int" Int     [function, total, symbol(_-Int_), left, hook(INT.sub)]
               > left:
                 Int ">>Int" Int    [function, symbol(_>>Int_), left, hook(INT.shr)]
               | Int "<<Int" Int    [function, symbol(_<<Int_), left, hook(INT.shl)]
               > Int "&Int" Int     [function, total, symbol(_&Int_), left, comm, hook(INT.and)]
               > Int "xorInt" Int   [function, total, symbol(_xorInt_), left, comm, hook(INT.xor)]
               > Int "|Int" Int     [function, total, symbol(_|Int_), left, comm, hook(INT.or)]
  syntax Int ::= "minInt" "(" Int "," Int ")" [function, total, hook(INT.min)]
               | "maxInt" "(" Int "," Int ")" [function, total, hook(INT.max)]
               | "absInt" "(" Int ")"         [function, total, hook(INT.abs)]
               | "log2Int" "(" Int ")"        [function, hook(INT.log2)]
               | "bitRangeInt" "(" Int "," Int "," Int ")" [function, hook(INT.bitRange)]
               | "signExtendBitRangeInt" "(" Int "," Int "," Int ")" [function, hook(INT.signExtendBitRange)]
  syntax Bool ::= Int "<=Int" Int   [function, total, symbol(_<=Int_), hook(INT.le), group(comparisonOperation)]
                | Int "<Int" Int    [function, total, symbol(_<Int_), hook(INT.lt), group(comparisonOperation)]
                | Int ">=Int" Int   [function, total, symbol(_>=Int_), hook(INT.ge), group(comparisonOperation)]
                | Int ">Int" Int    [function, total, symbol(_>Int_), hook(INT.gt), group(comparisonOperation)]
                | Int "==Int" Int   [function, total, symbol(_==Int_), comm, hook(INT.eq), group(comparisonOperation)]
                | Int "=/=Int" Int  [function, total, symbol(_=/=Int_), comm, hook(INT.ne), group(comparisonOperation)]
                | Int "dividesInt" Int [function, group(comparisonOperation)]
  rule I1:Int dividesInt I2:Int => (I2 %Int I1) ==Int 0
  syntax priority comparisonOperation > boolOperation
endmodule

module INT
  imports INT-COMMON
  syntax Int ::= freshInt(Int) [freshGenerator, function, total]
  rule freshInt(I:Int) => I
endmodule

module FLOAT-SYNTAX
  syntax Float [hook(FLOAT.Float)]
  syntax Float ::= r"([\\+\\-]?[0-9]+(\\.[0-9]*)?|\\.[0-9]+)([eE][\\+\\-]?[0-9]+)?([fFdD]|([pP][0-9]+[xX][0-9]+))?" [token, prec(1)]
  syntax Float ::= r"[\\+\\-]?Infinity([fFdD]|([pP][0-9]+[xX][0-9]+))?" [token, prec(3)]
  syntax Float ::= r"NaN([fFdD]|([pP][0-9]+[xX][0-9]+))?" [token, prec(3)]
endmodule

module FLOAT
  imports FLOAT-SYNTAX
endmodule

module STRING-SYNTAX
  syntax String [hook(STRING.String)]
  syntax String ::= r"[\\\"](([^\\\"\\n\\r\\\\])|([\\\\][nrtf\\\"\\\\])|([\\\\][x][0-9a-fA-F]{2})|([\\\\][u][0-9a-fA-F]{4})|([\\\\][U][0-9a-fA-F]{8}))*[\\\"]" [token]
endmodule

module STRING-COMMON
  imports STRING-SYNTAX
  imports INT
  imports FLOAT-SYNTAX
  imports BOOL
  syntax String ::= String "+String" String [function, total, left, hook(STRING.concat)]
  syntax Int ::= "lengthString" "(" String ")" [function, total, hook(STRING.length)]
  syntax String ::= "chrChar" "(" Int ")" [function, hook(STRING.chr)]
  syntax Int ::= "ordChar" "(" String ")" [function, hook(STRING.ord)]
  syntax String ::= "substrString" "(" String "," Int "," Int ")" [function, total, hook(STRING.substr)]
  syntax Int ::= "findString" "(" String "," String "," Int ")" [function, hook(STRING.find)]
               | "rfindString" "(" String "," String "," Int ")" [function, hook(STRING.rfind)]
               | "findChar" "(" String "," String "," Int ")" [function, hook(STRING.findChar)]
               | "rfindChar" "(" String "," String "," Int ")" [function, hook(STRING.rfindChar)]
  syntax String ::= "Bool2String" "(" Bool ")" [function, total]
  rule Bool2String(true) => "true"
  rule Bool2String(false) => "false"
  syntax Bool ::= "String2Bool" "(" String ")" [function]
  rule String2Bool("true") => true
  rule String2Bool("false") => false
  syntax String ::= "Float2String" "(" Float ")" [function, total, hook(STRING.float2string)]
  syntax Float ::= "String2Float" "(" String ")" [function, hook(STRING.string2float)]
  syntax Int ::= "String2Int" "(" String ")" [function, hook(STRING.string2int)]
  syntax String ::= "Int2String" "(" Int ")" [function, total, hook(STRING.int2string)]
  syntax String ::= "Base2String" "(" Int "," Int ")" [function, hook(STRING.base2string)]
  syntax Int ::= "String2Base" "(" String "," Int ")" [function, hook(STRING.string2base)]
  syntax String ::= "replaceAll" "(" String "," String "," String ")" [function, total, hook(STRING.replaceAll)]
                  | "replace" "(" String "," String "," String "," Int ")" [function, hook(STRING.replace)]
                  | "replaceFirst" "(" String "," String "," String ")" [function, total, hook(STRING.replaceFirst)]
  syntax Int ::= "countAllOccurrences" "(" String "," String ")" [function, total, hook(STRING.countAllOccurrences)]
  syntax Bool ::= String "==String" String [function, total, comm, hook(STRING.eq), group(comparisonOperation)]
                | String "=/=String" String [function, total, comm, hook(STRING.ne), group(comparisonOperation)]
                | String "<String" String [function, total, hook(STRING.lt), group(comparisonOperation)]
                | String "<=String" String [function, total, hook(STRING.le), group(comparisonOperation)]
                | String ">String" String [function, total, hook(STRING.gt), group(comparisonOperation)]
                | String ">=String" String [function, total, hook(STRING.ge), group(comparisonOperation)]
  syntax priority comparisonOperation > boolOperation
endmodule

module STRING
  imports STRING-COMMON
endmodule

module BYTES-SYNTAX
  imports STRING-SYNTAX
  syntax Bytes [hook(BYTES.Bytes)]
  syntax Bytes ::= r"b[\\\"](([ !#-\\[\\]-~])|([\\\\][tnfr\\\"\\\\])|([\\\\][x][0-9a-fA-F]{2}))*[\\\"]" [token]
endmodule

module BYTES-HOOKED
  imports BYTES-SYNTAX
  imports STRING
  imports MINT-SYNTAX
  syntax Bytes ::= ".Bytes" [function, total, hook(BYTES.empty)]
  syntax Endianness ::= "LE" [symbol(littleEndianBytes)] | "BE" [symbol(bigEndianBytes)]
  syntax Signedness ::= "Signed" [symbol(signedBytes)] | "Unsigned" [symbol(unsignedBytes)]
  syntax Int ::= "Bytes2Int" "(" Bytes "," Endianness "," Signedness ")" [function, total, hook(BYTES.bytes2int)]
  syntax Bytes ::= "Int2Bytes" "(" Int "," Int "," Endianness ")" [function, total, hook(BYTES.int2bytes)]
                 | "Int2Bytes" "(" Int "," Endianness "," Signedness ")" [function, total, symbol(Int2BytesNoLen)]
  rule Int2Bytes(I:Int, E:Endianness, Unsigned) => Int2Bytes((log2Int(I) +Int 8) /Int 8, I, E)
    requires I >Int 0 [priority(45)]
  rule Int2Bytes(0, _:Endianness, _) => .Bytes [priority(45)]
  rule Int2Bytes(I:Int, E:Endianness, Signed) => Int2Bytes((log2Int(I) +Int 9) /Int 8, I, E)
    requires I >Int 0 [priority(40)]
  rule Int2Bytes(I:Int, E:Endianness, Signed) => Int2Bytes((log2Int(~Int I) +Int 9) /Int 8, I, E)
    requires I <Int -1 [priority(40)]
  rule Int2Bytes(-1, E:Endianness, Signed) => Int2Bytes(1, -1, E) [priority(40)]
  syntax String ::= "Bytes2String" "(" Bytes ")" [function, total, hook(BYTES.bytes2string)]
                  | "Bytes2Hex" "(" Bytes ")" [function, total, hook(BYTES.bytes2hex)]
  syntax Bytes ::= "String2Bytes" "(" String ")" [function, total, hook(BYTES.string2bytes)]
  syntax Bytes ::= Bytes "[" Int "<-" Int "]" [function, hook(BYTES.update)]
  syntax Int ::= Bytes "[" Int "]" [function, hook(BYTES.get)]
  syntax Bytes ::= "substrBytes" "(" Bytes "," Int "," Int ")" [function, hook(BYTES.substr)]
                 | "replaceAtBytes" "(" Bytes "," Int "," Bytes ")" [function, hook(BYTES.replaceAt)]
                 | "memsetBytes" "(" Bytes "," Int "," Int "," Int ")" [function, hook(BYTES.memset)]
                 | "padRightBytes" "(" Bytes "," Int "," Int ")" [function, hook(BYTES.padRight)]
                 | "padLeftBytes" "(" Bytes "," Int "," Int ")" [function, hook(BYTES.padLeft)]
                 | "reverseBytes" "(" Bytes ")" [function, total, hook(BYTES.reverse)]
  syntax Int ::= "lengthBytes" "(" Bytes ")" [function, total, hook(BYTES.length)]
  syntax Bytes ::= Bytes "+Bytes" Bytes [function, total, right, hook(BYTES.concat)]
  syntax {Width} MInt{Width} ::= "lengthBytes" "(" Bytes ")" [function, total, hook(BYTES.lengthMInt)]
  syntax {Width} MInt{Width} ::= Bytes "[" MInt{Width} "]" [function, hook(BYTES.getMInt)]
  syntax {Width} Bytes ::= Bytes "[" MInt{Width} "<-" MInt{Width} "]" [function, hook(BYTES.updateMInt)]
  syntax {Width} Bytes ::=
      "substrBytes" "(" Bytes "," MInt{Width} "," MInt{Width} ")" [function, hook(BYTES.substrMInt)]
    | "replaceAtBytes" "(" Bytes "," MInt{Width} "," Bytes ")" [function, hook(BYTES.replaceAtMInt)]
    | "padRightBytes" "(" Bytes "," MInt{Width} "," MInt{Width} ")" [function, hook(BYTES.padRightMInt)]
    | "padLeftBytes" "(" Bytes "," MInt{Width} "," MInt{Width} ")" [function, hook(BYTES.padLeftMInt)]
endmodule

module BYTES
  imports BYTES-HOOKED
endmodule

module ID-SYNTAX
  syntax Id [token]
endmodule

// Programs can use any name. In a rule, a name has to be declared, because any other word is a
// variable or a mistake.
module ID-SYNTAX-PROGRAM-PARSING
  imports ID-SYNTAX
  syntax Id ::= r"[A-Za-z_][A-Za-z0-9_]*" [prec(1), token]
endmodule

module ID-COMMON
  imports ID-SYNTAX
  imports STRING
  syntax String ::= "Id2String" "(" Id ")" [function, total, hook(STRING.token2string)]
  syntax Id ::= "String2Id" "(" String ")" [function, total, hook(STRING.string2token)]
  syntax Id ::= "freshId" "(" Int ")" [freshGenerator, function, total]
  rule freshId(I:Int) => String2Id("_" +String Int2String(I))
endmodule

module ID
  imports ID-COMMON
endmodule

module K-EQUAL-SYNTAX
  imports BOOL
  syntax Bool ::= left:
                  K "==K" K  [function, total, comm, symbol(_==K_), hook(KEQUAL.eq), group(comparisonOperation)]
                | K "=/=K" K [function, total, comm, symbol(_=/=K_), hook(KEQUAL.ne), group(comparisonOperation)]
  syntax priority comparisonOperation > boolOperation
  syntax {Sort} Sort ::= "#if" Bool "#then" Sort "#else" Sort "#fi" [function, total, symbol(ite), hook(KEQUAL.ite)]
endmodule

module K-EQUAL
  imports K-EQUAL-SYNTAX
endmodule

module MAP
  imports BOOL
  imports INT
  imports LIST
  imports SET
  syntax Map [hook(MAP.Map), unit(.Map), element(_|->_), concat(_Map_)]
  syntax Map ::= KItem "|->" KItem [function, total, symbol(_|->_), hook(MAP.element)]
               > Map Map           [left, function, symbol(_Map_), hook(MAP.concat)]
  syntax Map ::= ".Map"            [function, total, symbol(.Map), hook(MAP.unit)]
  syntax non-assoc _|->_
  syntax KItem ::= Map "[" KItem "]" [function, symbol(Map:lookup), hook(MAP.lookup)]
                 | Map "[" KItem "]" "orDefault" KItem [function, total, symbol(Map:lookupOrDefault), hook(MAP.lookupOrDefault)]
  syntax Map ::= Map "[" KItem "<-" KItem "]" [function, total, symbol(Map:update), hook(MAP.update), prefer]
               | Map "[" KItem "<-" "undef" "]" [function, total, symbol(_[_<-undef]), hook(MAP.remove)]
               | Map "-Map" Map [function, total, hook(MAP.difference)]
               | "updateMap" "(" Map "," Map ")" [function, total, hook(MAP.updateAll)]
               | "removeAll" "(" Map "," Set ")" [function, total, hook(MAP.removeAll)]
  syntax Set ::= "keys" "(" Map ")" [function, total, hook(MAP.keys)]
  syntax List ::= "keys_list" "(" Map ")" [function, hook(MAP.keys_list)]
                | "values" "(" Map ")" [function, hook(MAP.values)]
  syntax Bool ::= KItem "in_keys" "(" Map ")" [function, total, hook(MAP.in_keys), group(comparisonOperation)]
                | Map "<=Map" Map [function, total, hook(MAP.inclusion), group(comparisonOperation)]
  syntax Int ::= "size" "(" Map ")" [function, total, symbol(sizeMap), hook(MAP.size)]
  syntax KItem ::= "choice" "(" Map ")" [function, symbol(Map:choice), hook(MAP.choice)]
  syntax priority comparisonOperation > boolOperation
endmodule

module SET
  imports BOOL
  imports INT
  syntax Set [hook(SET.Set), unit(.Set), element(SetItem), concat(_Set_)]
  syntax Set ::= Set Set [left, function, symbol(_Set_), hook(SET.concat)]
               | ".Set"  [function, total, symbol(.Set), hook(SET.unit)]
               | "SetItem" "(" KItem ")" [function, total, symbol(SetItem), hook(SET.element)]
               | Set "|Set" Set [left, function, total, comm, hook(SET.union)]
               | "intersectSet" "(" Set "," Set ")" [function, total, comm, hook(SET.intersection)]
               | Set "-Set" Set [function, total, symbol(Set:difference), hook(SET.difference)]
  syntax Bool ::= KItem "in" Set [function, total, symbol(Set:in), hook(SET.in), group(comparisonOperation)]
                | Set "<=Set" Set [function, total, hook(SET.inclusion), group(comparisonOperation)]
  syntax Int ::= "size" "(" Set ")" [function, total, hook(SET.size)]
  syntax KItem ::= "choice" "(" Set ")" [function, symbol(Set:choice), hook(SET.choice)]
  syntax priority comparisonOperation > boolOperation
endmodule

module LIST
  imports INT
  imports BOOL
  imports MINT-SYNTAX
  syntax List [hook(LIST.List), unit(.List), element(ListItem), concat(_List_)]
  syntax List ::= List List [left, function, total, symbol(_List_), hook(LIST.concat)]
                | ".List"   [function, total, symbol(.List), hook(LIST.unit)]
                | "ListItem" "(" KItem ")" [function, total, symbol(ListItem), hook(LIST.element)]
                | "pushList" "(" KItem "," List ")" [function, total, symbol(pushList), hook(LIST.push)]
  syntax KItem ::= List "[" Int "]" [function, symbol(List:get), hook(LIST.get)]
  syntax List ::= List "[" Int "<-" KItem "]" [function, symbol(List:set), hook(LIST.update)]
                | "makeList" "(" Int "," KItem ")" [function, hook(LIST.make)]
                | "updateList" "(" List "," Int "," List ")" [function, hook(LIST.updateAll)]
                | "fillList" "(" List "," Int "," Int "," KItem ")" [function, hook(LIST.fill)]
                | "range" "(" List "," Int "," Int ")" [function, symbol(List:range), hook(LIST.range)]
  syntax Bool ::= KItem "in" List [function, total, symbol(_inList_), hook(LIST.in), group(comparisonOperation)]
  syntax Int ::= "size" "(" List ")" [function, total, symbol(sizeList), hook(LIST.size)]
  syntax priority comparisonOperation > boolOperation
  syntax {Width} KItem ::= List "[" MInt{Width} "]" [function, symbol(List:getMInt), hook(LIST.getMInt)]
  syntax {Width} List ::= List "[" MInt{Width} "<-" KItem "]" [function, symbol(List:setMInt), hook(LIST.updateMInt)]
  syntax {Width} MInt{Width} ::= "size" "(" List ")" [function, symbol(sizeMInt), hook(LIST.sizeMInt)]
endmodule

module COLLECTIONS
  imports LIST
  imports SET
  imports MAP
  syntax List ::= "Set2List" "(" Set ")" [function, total, hook(SET.set2list)]
  syntax Set ::= "List2Set" "(" List ")" [function, total, hook(SET.list2set)]
endmodule

module MINT-SYNTAX
  syntax {Width} MInt{Width} [hook(MINT.MInt)]
  syntax {Width} MInt{Width} ::= r"[\\+\\-]?[0-9]+[pP]{Width}" [token, prec(3)]
endmodule

module MINT
  imports MINT-SYNTAX
  imports INT
  imports BOOL
  imports BYTES
  imports LIST
  syntax {Width} Int ::= "bitwidthMInt" "(" MInt{Width} ")" [function, total, hook(MINT.bitwidth)]
  syntax {Width} Int ::= "MInt2Signed" "(" MInt{Width} ")" [function, total, hook(MINT.svalue)]
                       | "MInt2Unsigned" "(" MInt{Width} ")" [function, total, hook(MINT.uvalue)]
  syntax {Width} MInt{Width} ::= "Int2MInt" "(" Int ")" [function, total, hook(MINT.integer)]
  syntax {Width} Bytes ::= "MInt2Bytes" "(" MInt{Width} ")" [function, total, hook(MINT.MInt2bytes)]
  syntax {Width} MInt{Width} ::= "Bytes2MInt" "(" Bytes ")" [function, total, hook(MINT.bytes2MInt)]
  syntax {Width} MInt{Width} ::=
      "~MInt" MInt{Width}               [function, total, hook(MINT.not)]
    | "--MInt" MInt{Width}              [function, total, hook(MINT.neg)]
    > left:
      MInt{Width} "^MInt" MInt{Width}   [function, total, hook(MINT.pow)]
    > left:
      MInt{Width} "*MInt" MInt{Width}   [function, total, hook(MINT.mul)]
    | MInt{Width} "/sMInt" MInt{Width}  [function, hook(MINT.sdiv)]
    | MInt{Width} "%sMInt" MInt{Width}  [function, hook(MINT.srem)]
    | MInt{Width} "/uMInt" MInt{Width}  [function, hook(MINT.udiv)]
    | MInt{Width} "%uMInt" MInt{Width}  [function, hook(MINT.urem)]
    > left:
      MInt{Width} "+MInt" MInt{Width}   [function, total, hook(MINT.add)]
    | MInt{Width} "-MInt" MInt{Width}   [function, total, hook(MINT.sub)]
    > left:
      MInt{Width} "<<MInt" MInt{Width}  [function, hook(MINT.shl)]
    | MInt{Width} ">>aMInt" MInt{Width} [function, hook(MINT.ashr)]
    | MInt{Width} ">>lMInt" MInt{Width} [function, hook(MINT.lshr)]
    > left:
      MInt{Width} "&MInt" MInt{Width}   [function, total, hook(MINT.and)]
    > left:
      MInt{Width} "xorMInt" MInt{Width} [function, total, hook(MINT.xor)]
    > left:
      MInt{Width} "|MInt" MInt{Width}   [function, total, hook(MINT.or)]
  syntax {Width} Bool ::=
      MInt{Width} "<sMInt" MInt{Width}  [function, total, hook(MINT.slt), group(comparisonOperation)]
    | MInt{Width} "<uMInt" MInt{Width}  [function, total, hook(MINT.ult), group(comparisonOperation)]
    | MInt{Width} "<=sMInt" MInt{Width} [function, total, hook(MINT.sle), group(comparisonOperation)]
    | MInt{Width} "<=uMInt" MInt{Width} [function, total, hook(MINT.ule), group(comparisonOperation)]
    | MInt{Width} ">sMInt" MInt{Width}  [function, total, hook(MINT.sgt), group(comparisonOperation)]
    | MInt{Width} ">uMInt" MInt{Width}  [function, total, hook(MINT.ugt), group(comparisonOperation)]
    | MInt{Width} ">=sMInt" MInt{Width} [function, total, hook(MINT.sge), group(comparisonOperation)]
    | MInt{Width} ">=uMInt" MInt{Width} [function, total, hook(MINT.uge), group(comparisonOperation)]
    | MInt{Width} "==MInt" MInt{Width}  [function, total, hook(MINT.eq), group(comparisonOperation)]
    | MInt{Width} "=/=MInt" MInt{Width} [function, total, hook(MINT.ne), group(comparisonOperation)]
  syntax {Width} MInt{Width} ::=
      "sMaxMInt" "(" MInt{Width} "," MInt{Width} ")" [function, total, hook(MINT.smax)]
    | "sMinMInt" "(" MInt{Width} "," MInt{Width} ")" [function, total, hook(MINT.smin)]
    | "uMaxMInt" "(" MInt{Width} "," MInt{Width} ")" [function, total, hook(MINT.umax)]
    | "uMinMInt" "(" MInt{Width} "," MInt{Width} ")" [function, total, hook(MINT.umin)]
  syntax {Width1, Width2} MInt{Width1} ::=
      "roundMInt" "(" MInt{Width2} ")"      [function, total, hook(MINT.round)]
    | "signExtendMInt" "(" MInt{Width2} ")" [function, total, hook(MINT.sext)]
  syntax priority comparisonOperation > boolOperation
endmodule

// Not in K: machine integers that carry their number of bits, and memory. Both arguments of an
// operation have the same number, except for the distance of a shift.
module BITS
  imports INT
  imports BOOL
  syntax Bits [hook(BITS.Bits)]
  syntax Bits ::= r"[0-9]+p[0-9]+" [token, prec(3)]
  syntax Bits ::= "bits" "(" Int "," Int ")" [function, symbol(bits), hook(BITS.bits)]
  syntax Int ::= "unsigned" "(" Bits ")" [function, total, hook(BITS.unsigned)]
               | "signed" "(" Bits ")"   [function, total, hook(BITS.signed)]
               | "width" "(" Bits ")"    [function, total, hook(BITS.width)]
  syntax Bits ::= "zext" "(" Bits "," Int ")"          [function, hook(BITS.zext)]
                | "sext" "(" Bits "," Int ")"          [function, hook(BITS.sext)]
                | "truncate" "(" Bits "," Int ")"      [function, hook(BITS.truncate)]
                | "slice" "(" Bits "," Int "," Int ")" [function, hook(BITS.slice)]
                | "concat" "(" Bits "," Bits ")"       [function, hook(BITS.concat)]
                | "popcount" "(" Bits ")"              [function, total, hook(BITS.popcount)]
                // One of two values of the same width. If the condition isn't known, the result is
                // still one value, where a rule for each case would split the run.
                | "pick" "(" Bool "," Bits "," Bits ")" [function, hook(BITS.pick)]
                | "lzcount" "(" Bits ")"               [function, total, hook(BITS.lzcount)]
  syntax Bits ::=
      "~Bits" Bits         [function, total, hook(BITS.not)]
    | "--Bits" Bits        [function, total, hook(BITS.neg)]
    > left:
      Bits "*Bits" Bits    [function, hook(BITS.mul)]
    | Bits "/sBits" Bits   [function, hook(BITS.sdiv)]
    | Bits "%sBits" Bits   [function, hook(BITS.srem)]
    | Bits "/uBits" Bits   [function, hook(BITS.udiv)]
    | Bits "%uBits" Bits   [function, hook(BITS.urem)]
    > left:
      Bits "+Bits" Bits    [function, hook(BITS.add)]
    | Bits "-Bits" Bits    [function, hook(BITS.sub)]
    > left:
      Bits "<<Bits" Bits   [function, total, hook(BITS.shl)]
    | Bits ">>aBits" Bits  [function, total, hook(BITS.ashr)]
    | Bits ">>lBits" Bits  [function, total, hook(BITS.lshr)]
    > left:
      Bits "&Bits" Bits    [function, hook(BITS.and)]
    > left:
      Bits "xorBits" Bits  [function, hook(BITS.xor)]
    > left:
      Bits "|Bits" Bits    [function, hook(BITS.or)]
  syntax Bool ::=
      Bits "==Bits" Bits   [function, hook(BITS.eq), group(comparisonOperation)]
    | Bits "<uBits" Bits   [function, hook(BITS.ult), group(comparisonOperation)]
    | Bits "<=uBits" Bits  [function, hook(BITS.ule), group(comparisonOperation)]
    | Bits "<sBits" Bits   [function, hook(BITS.slt), group(comparisonOperation)]
    | Bits "<=sBits" Bits  [function, hook(BITS.sle), group(comparisonOperation)]
  syntax priority comparisonOperation > boolOperation
endmodule

// Not in K: floating-point numbers as their bits.
module FLOAT-BITS
  imports BITS
  syntax Bits ::= "fadd" "(" Bits "," Bits ")" [function, hook(BITS.fadd)]
                | "fsub" "(" Bits "," Bits ")" [function, hook(BITS.fsub)]
                | "fmul" "(" Bits "," Bits ")" [function, hook(BITS.fmul)]
                | "fdiv" "(" Bits "," Bits ")" [function, hook(BITS.fdiv)]
                | "fneg" "(" Bits ")"          [function, hook(BITS.fneg)]
                | "fabs" "(" Bits ")"          [function, hook(BITS.fabs)]
                | "fsqrt" "(" Bits ")"         [function, hook(BITS.fsqrt)]
                | "fceil" "(" Bits ")"         [function, hook(BITS.fceil)]
                | "ffloor" "(" Bits ")"        [function, hook(BITS.ffloor)]
                | "ftrunc" "(" Bits ")"        [function, hook(BITS.ftrunc)]
                | "fround" "(" Bits ")"        [function, hook(BITS.fround)]
                | "float2float" "(" Bits "," Int ")" [function, hook(BITS.float2float)]
                | "int2float" "(" Int "," Int ")"    [function, hook(BITS.int2float)]
  syntax Int ::= "float2int" "(" Bits ")" [function, hook(BITS.float2int)]
  syntax Bool ::= "feq" "(" Bits "," Bits ")" [function, hook(BITS.feq)]
                | "flt" "(" Bits "," Bits ")" [function, hook(BITS.flt)]
                | "fle" "(" Bits "," Bits ")" [function, hook(BITS.fle)]
                | "fnan" "(" Bits ")"         [function, hook(BITS.fnan)]
                | "isFinite" "(" Bits ")"     [function, hook(BITS.ffinite)]
endmodule

// Not in K. The last argument of `load` and `store` says whether the byte at the lowest address is
// the most significant one.
module MEMORY
  imports BITS
  imports BYTES
  imports MAP
  syntax Memory ::= "filled" "(" Bits ")"           [symbol(filled)]
                  | "memory" "(" Memory "," Map ")" [symbol(memory)]
  syntax Bits ::= "load" "(" Memory "," Bits "," Int "," Bool ")" [function, hook(MEMORY.load)]
  syntax Memory ::= "store" "(" Memory "," Bits "," Bits "," Bool ")" [function, hook(MEMORY.store)]
                  | "put" "(" Memory "," Bits "," Bytes ")"           [function, hook(MEMORY.put)]
endmodule

module K-IO
  imports LIST
  imports STRING
  syntax Stream ::= #buffer(K) | #istream(Int) | #ostream(Int) | #parseInput(String, String)
endmodule

module DOMAINS-SYNTAX
  imports BOOL-SYNTAX
  imports UNSIGNED-INT-SYNTAX
  imports STRING-SYNTAX
  imports ID-SYNTAX
endmodule

module DOMAINS
  imports DOMAINS-SYNTAX
  imports BOOL
  imports INT
  imports FLOAT
  imports STRING
  imports ID
  imports K-EQUAL
  imports LIST
  imports SET
  imports MAP
  imports K-IO
endmodule
