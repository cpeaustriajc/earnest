---- MODULE SimLocal ----
VARIABLE x
Init == x = 0
Next == LET S == {x,1} IN \E i \in S : x' = i
Inv == x = 0
====
