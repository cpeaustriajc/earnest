---- MODULE Partial ----
VARIABLES x,y
Init == x = 0 /\ y = 0
Next == UNCHANGED <<x,y>>
Spec == Init /\ [][Next]_x
Prop == [](y = 0)
====
