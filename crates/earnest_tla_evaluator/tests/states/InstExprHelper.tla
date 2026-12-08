---- MODULE InstExprHelper ----
EXTENDS Naturals
VARIABLE v
InitZero == v = 0
Step == v < 2 /\ v' = v + 1
Keep == UNCHANGED v
====
