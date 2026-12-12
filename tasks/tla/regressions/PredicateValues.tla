---- MODULE PredicateValues ----
EXTENDS Naturals
VARIABLE x
Init == x=0
Next == x'=1
AlwaysBad == IF x = 0 THEN {} ELSE {}
Later == IF x=0 THEN TRUE ELSE {}
Edge == IF x'=1 THEN 0 ELSE TRUE
BadFunction[i \in {0}] == x
====
