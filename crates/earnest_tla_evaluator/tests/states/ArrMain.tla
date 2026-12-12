---- MODULE ArrMain ----
EXTENDS Naturals
VARIABLE f
A == INSTANCE InstArrHelper WITH v <- f[1]
Init == f = [i \in {1, 2} |-> 0]
Next == f[1] = 0 /\ f' = [f EXCEPT ![1] = 1] /\ A!Set(1)
====
