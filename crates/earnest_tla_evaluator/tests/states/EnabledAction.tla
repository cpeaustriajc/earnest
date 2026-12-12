---- MODULE EnabledAction ----
EXTENDS Naturals
VARIABLES x, y
Init == x = 0 /\ y = 0
Inc == x < 1 /\ x' = x + 1
Dead == x < 0 /\ x' = 1
Next ==
    IF ENABLED Inc /\ ~ENABLED Dead
    THEN Inc /\ y' = y + 1 /\ ENABLED (x' = 2)
    ELSE UNCHANGED <<x, y>> /\ ENABLED (x' = 99)
====
