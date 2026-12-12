---- MODULE SimNested ----
EXTENDS Naturals
VARIABLE x
Init == x=0
Next == (\E i \in 1..3 : x'=i) \/ x'=4
Inv == x#3
====
