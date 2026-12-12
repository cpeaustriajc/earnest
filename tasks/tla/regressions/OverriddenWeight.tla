---- MODULE OverriddenWeight ----
EXTENDS Naturals, TLC
VARIABLE x
Init == x = 0
Next == x' = 1 - x
Ignore(a) == 0
Id(a) == a
Apply(Op(_), v) == Op(v)
Inv == (x = x) /\ (TLCEval(Apply(Ignore, x)) = 0)
====
