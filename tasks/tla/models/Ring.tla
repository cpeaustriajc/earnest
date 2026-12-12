---- MODULE Ring ----
EXTENDS Naturals
CONSTANT N
VARIABLE x
Init == x = 0
Next == x' = (x + 1) % N
Inv == x \in 0..(N-1)
====
