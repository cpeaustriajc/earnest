---- MODULE SafetyProperties ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Several == x \in 0..2
Next == x' = 1 - x
Zero == x = 0
Increasing == [][x' > x]_x
Decreasing == [][x' < x]_x
BadComparison == [][x' = "a"]_x
====
