---- MODULE IndexedAction ----
EXTENDS Naturals
VARIABLE x
Start[i \in 0..1] == x = i
Step[i \in 0..1] == x' = i
Init == Start[0]
Next == \E n \in 0..1 : Step[n]
Inv == x = 0
====
