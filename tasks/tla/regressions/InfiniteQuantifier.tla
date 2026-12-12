---- MODULE InfiniteQuantifier ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Next == x' = 1
Predicate == \A P \in {LET K == {0,1} IN {n \in Nat : n \in K}} : [](x \in P)
Function == \A F \in {[n \in Nat |-> n \in K] : K \in {{0, 1}}} : []F[x]
====
