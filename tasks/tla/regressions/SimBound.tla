---- MODULE SimBound ----
EXTENDS Naturals
VARIABLE x, y
Init == /\ x = 0
        /\ y = 0
Next == \E a \in 1..3, b \in 0..1:
        /\ a # 2
        /\ x' = 10 * a + b
        /\ y' = y + 1
Inv == y < 4
====
