---- MODULE EarlyFailure ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Next == (x' = 1) \/ (x' = 1 \div 0)
Inv == x = 0
====
