---- MODULE Count ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Next == x' = x + 1
Limit == x < 3
Inv == x <= 2
Spec == Init /\ [][Next]_x
====
