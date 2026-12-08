---- MODULE InstSubVarHelper ----
EXTENDS Naturals
VARIABLE u
Init == u = 1
Next == u < 3 /\ u' = u + 1
====
