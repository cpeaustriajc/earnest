---- MODULE Branching ----
EXTENDS Naturals
VARIABLES x, y
Init == x = 0 /\ y = 0
Next ==
    LET Step(delta) == x + delta
        Map[k \in 0..2] == k * 10
    IN /\ x < 3
       /\ x' = IF x = 0 THEN 1 ELSE Step(1)
       /\ y' = CASE x = 0 -> Map[1]
                 [] x = 1 -> Map[2]
                 [] OTHER -> 99
====
