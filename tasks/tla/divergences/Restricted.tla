---- MODULE Restricted ----
VARIABLE x
Init == x \in {0,1}
Next == UNCHANGED x
Base == Init /\ [][Next]_x
Spec == Base /\ <>(x=1)
Move == x=0 /\ x'=1
Fair == Base /\ WF_x(Move)
Start == x=1
Safe == [](x=1)
Later == <>[](x=1)
====
