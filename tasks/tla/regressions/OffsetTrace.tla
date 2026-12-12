---- MODULE OffsetTrace ----
EXTENDS TLC, Naturals
VARIABLES x,t
Init == t=0 /\ x \in 0..8
Next == t'=t+1 /\ x' \in 0..8
Inv == TLCGet("level") < 5
====
