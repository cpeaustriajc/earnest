---- MODULE AssertWhere ----
EXTENDS TLC
VARIABLE x
Init == x = 0
Initial == x = 0 /\ Assert(FALSE,"initial")
Next == x' = 1
Bad == x' = 1 /\ Assert(FALSE,"next")
Inv == Assert(x = 0,"invariant")
====
