// What programs in the tree look like: like C, in all languages. Types have their size in their name.
// JavaScript has only numbers and Booleans, so its parameters and its result have a type, and nothing
// else needs one. Structures, arrays, `switch`, `goto` and the address of a variable aren't there:
// write a field as `*(int32*) (p + 8)`.

module TREE-SYNTAX
  imports INT-SYNTAX
  imports BOOL-SYNTAX
  imports ID-SYNTAX
  imports BITS

  syntax Named ::= "int8"   [symbol(int8)]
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
  syntax Type ::= Named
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
  // Any expression, in a rewrite rule. Without a type it stands for one of any number type.
  syntax Exp ::= Id ":" "Exp"                    [symbol(untypedHole)]
               | Id ":" Named                    [symbol(typedHole)]
               | Id ":" "(" Type ")"             [symbol(pointerHole)]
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
                // Any statement, in a rewrite rule.
                | Id ":" "Stmt"                               [symbol(statementHole)]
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
  // One side of a rewrite rule.
  syntax Code ::= Exp | Stmts
endmodule
