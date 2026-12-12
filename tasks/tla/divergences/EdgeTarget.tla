---- MODULE EdgeTarget ----
VARIABLE x
Init == x=0
Next == x'=1
P == ([][x'=0]_x) \/ ([][x'=0]_x)
====
