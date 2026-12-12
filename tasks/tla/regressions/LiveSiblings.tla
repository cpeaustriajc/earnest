---- MODULE LiveSiblings ----
EXTENDS TLC
VARIABLE x
Init == x = 0
Next == (x' = 1) \/ (TLCGet("distinct") = 2 /\ x' = 2)
Inv == x # 2
====
