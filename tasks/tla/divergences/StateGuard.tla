---- MODULE StateGuard ----
EXTENDS Naturals
VARIABLE x
Init == x \in 0..2
Next == x' \in 0..3
Bound(n) == [](x < n)
Spec == Init /\ [][Next]_x /\ Bound(2)
Safe == x < 2
Stable == [][x' < 2]_x
Reaches == <>(x = 1)
====
