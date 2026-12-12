---- MODULE Restrict ----
VARIABLE x
Init == x = 0
Next == x' = 1
Zero == x = 0
Spec == Init /\ [][Next]_x /\ []Zero
====
