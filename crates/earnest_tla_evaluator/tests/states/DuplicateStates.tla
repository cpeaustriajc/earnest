---- MODULE DuplicateStates ----
EXTENDS Naturals
VARIABLES x, y
Init ==
    \/ (x = 0 /\ y = 0)
    \/ (x = 0 /\ y = 0)
    \/ (x = 1 /\ y = 0)
Next ==
    \/ (x = 0 /\ x' = 1 /\ y' = 0)
    \/ (x = 0 /\ x' = 2 /\ y' = 0)
    \/ (x = 1 /\ x' = 2 /\ y' = 0)
    \/ (x = 2 /\ x' = 2 /\ y' = 0)
====
