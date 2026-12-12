---- MODULE Split ----
VARIABLES x,y
Left == x'=0 /\ y'=1
Right == x # y /\ x'=1 /\ y'=1
Step == Left \cdot Right
====
