---- MODULE PrimesAndAliases ----
EXTENDS Naturals
VARIABLES x, y
V == x
P == x'
Sum == x + y
Init == V = 0 /\ y = 1
Next ==
    \/ (x = 0 /\ V' = 1 /\ y' = 2 /\ Sum' = 3 /\ (x + y)' = 3)
    \/ (x = 1 /\ P = 2 /\ y' = 3 /\ (x + y)' = 5)
====
