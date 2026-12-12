---- MODULE InstOvHelper ----
EXTENDS Naturals
VARIABLE x
Op == 1
Limit == 1
Init == x = Op
Step == x < Limit /\ x' = x + 1
====
