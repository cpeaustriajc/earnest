---- MODULE OperatorVarParams ----
EXTENDS Naturals
VARIABLES x, y
Set(v, n) == v = n
Inc(v) == v' = v + 1
Same(e) == e' = e
CheckSame(e) == e = e'
Init == Set(x, 0) /\ Set(y, 1)
Next == x < 2 /\ Inc(x) /\ Same(y) /\ CheckSame(y + 2)
====
