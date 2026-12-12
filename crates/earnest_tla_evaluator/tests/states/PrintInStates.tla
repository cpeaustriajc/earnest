---- MODULE PrintInStates ----
EXTENDS Naturals, TLC
VARIABLE x
Init == x = 0 /\ PrintT("init")
Next == x < 2 /\ x' = x + 1 /\ PrintT(x')
====
