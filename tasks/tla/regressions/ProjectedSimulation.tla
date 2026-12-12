---- MODULE ProjectedSimulation ----
EXTENDS TLC, Naturals
VARIABLE x
Init == x=0
Next == x'=1
P == x=0
V == x
Inv == TLCGet("level")<6
====
