---- MODULE Levels ----
EXTENDS Naturals, TLC
VARIABLE x
ASSUME TLCGet("level") = 0
Init == x = TLCGet("level")
Next == x < 3 /\ x' = TLCGet("level") /\ TLCGet("level")' = x + 2
Inv == TLCGet("level") = x + 1
Step == TLCGet("level")' = TLCGet("level") + 1
Limit == TLCGet("level") <= 4
Post == TLCGet("level") = 0
====
