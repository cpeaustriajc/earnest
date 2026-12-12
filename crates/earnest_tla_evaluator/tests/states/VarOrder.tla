---- MODULE VarOrder ----
EXTENDS Naturals, BaseVars
VARIABLES b, a
Init == z = 3 /\ b = 1 /\ a = 2
Next == a < 3 /\ a' = a + 1 /\ UNCHANGED <<b, z>>
====
