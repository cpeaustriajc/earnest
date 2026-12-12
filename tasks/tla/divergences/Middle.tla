---- MODULE Middle ----
VARIABLE x
Init == x=0
Next == UNCHANGED x /\ ((x'=1) \cdot (x'=0))
Possible == ENABLED Next
====
