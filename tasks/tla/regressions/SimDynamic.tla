---- MODULE SimDynamic ----
EXTENDS TLC, Naturals
VARIABLE x
Init == x=0
Pair(n) == x'=n \/ x'=n+1
Next == Pair(x)
A == TLCGet("action")
Inv == TLCGet("level")=1 \/ /\ A.name = "Pair"
                             /\ A.location.beginLine = 6
                             /\ A.location.beginColumn = 9
                             /\ A.location.endColumn = 15
====
