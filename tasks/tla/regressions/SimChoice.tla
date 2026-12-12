---- MODULE SimChoice ----
EXTENDS Naturals
VARIABLE x, y
Init == /\ x \in 1..3
        /\ y = 0
Increment == /\ x' = x + 1
             /\ y' = y + 1
Disabled == /\ y > 5
            /\ UNCHANGED <<x,y>>
Double == /\ x' = x * 2
          /\ y' = y + 1
Next == \/ Increment
        \/ Disabled
        \/ Double
Inv == y < 4
====
