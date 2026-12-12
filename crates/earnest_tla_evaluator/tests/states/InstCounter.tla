---- MODULE InstCounter ----
EXTENDS Naturals
CONSTANT Limit
VARIABLE c
Init == c = 0
Step == c < Limit /\ c' = c + 1
Stutter == UNCHANGED c
Spec == Init /\ [][Step]_c
====
