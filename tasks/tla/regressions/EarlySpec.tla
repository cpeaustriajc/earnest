---- MODULE EarlySpec ----
EXTENDS TLC
VARIABLE flag
ASSUME {op.name : op \in TLCGet("spec").inits} = {"Init"}
ASSUME {op.name : op \in TLCGet("spec").actions} = {"Toggle"}
Init == flag = FALSE
Toggle == flag' = ~flag
Spec == Init /\ [][Toggle]_flag
====
