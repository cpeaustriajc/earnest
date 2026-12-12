---- MODULE Quantifiers ----
EXTENDS Naturals
VARIABLES x, y
Init ==
    /\ \E v \in 1..2 : x = v
    /\ y = CHOOSE k \in 1..3 : k > 1
Next ==
    /\ \E <<u, v>> \in {1, 2} \X {10, 20} :
        /\ u > x
        /\ x' = u
        /\ y' = v
    /\ \A d \in 1..2 : d <= y'
====
