---- MODULE Predicates ----
VARIABLE x
Init == x = 0
Next == x = 1 /\ UNCHANGED x
Arg(value) == value
====
