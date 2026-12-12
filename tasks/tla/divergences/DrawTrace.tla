---- MODULE DrawTrace ----
EXTENDS Naturals, TLC
VARIABLE x, y
Init == x = 0 /\ y = 0
Next == x' = RandomElement(0..1) /\ y' = RandomElement(0..1)
Inv == x = y
====
