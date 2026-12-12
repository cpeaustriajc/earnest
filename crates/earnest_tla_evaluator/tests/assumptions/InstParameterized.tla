---- MODULE InstParameterized ----
EXTENDS Naturals, TLC
Double(x) == x + x
I(p) == INSTANCE InstBox WITH X <- p + 1
M(Op(_)) == INSTANCE InstMapper WITH F <- Op
A == INSTANCE InstBadMod
Box == INSTANCE InstBox WITH X <- 10
AddInst == INSTANCE InstAdder WITH F <- +
----
MulInst == INSTANCE InstAdder WITH F <- LAMBDA p, q : p * q
SmallInst == INSTANCE InstAdder WITH F <- A!Small
ShiftInst == INSTANCE InstMapper WITH F <- Box!AddTo
ASSUME PrintT(<<I(10)!Get, M(Double)!ApplyMap(3), M(LAMBDA y : y + 3)!ApplyMap(3), AddInst!Combine(2, 3), MulInst!Combine(2, 3), SmallInst!Combine(2, 3), ShiftInst!ApplyMap(5)>>)
====
