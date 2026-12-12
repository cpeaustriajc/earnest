---- MODULE PrefixCache ----
EXTENDS Naturals, TLC
VARIABLE x
Init == x=0
Next == x' = IF x < 1025 THEN x+1 ELSE x
P == \A F \in {LET S == ToString(123456+1) IN [n \in Nat |-> S]} : <>(F[x] = ToString(765432+1))
====
