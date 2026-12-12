---- MODULE ModelValues ----
CONSTANTS M1, M2, Nodes
VARIABLES state, owner
Init == state = M1 /\ owner \in Nodes
Next ==
    \/ (state = M1 /\ state' = M2 /\ UNCHANGED owner)
    \/ (state = M2 /\ state' = M1 /\ owner' \in Nodes \ {owner})
====
