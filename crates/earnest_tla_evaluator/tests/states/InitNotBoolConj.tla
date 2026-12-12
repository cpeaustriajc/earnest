---- MODULE InitNotBoolConj ----
VARIABLE x
Init == x = 1 /\ 2
Next == UNCHANGED x
====
