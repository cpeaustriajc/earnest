---- MODULE SimQuantifiedBranches ----
EXTENDS TLC, Naturals
VARIABLE x
Init == x=0
Pair(n) == x'=n \/ x'=n+1
Forward(n) == Pair(n)
Next == \E i \in {1,2}: Forward(i)
A == TLCGet("action")
Inv == x=0 \/ /\ A.name = "Pair"
              /\ A.parameters = <<"n">>
              /\ A.location.beginLine = 5
              /\ IF x=A.context.n
                    THEN A.location.beginColumn=12 /\ A.location.endColumn=15
                    ELSE A.location.beginColumn=20 /\ A.location.endColumn=25
====
