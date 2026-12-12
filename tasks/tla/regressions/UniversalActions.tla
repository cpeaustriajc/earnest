---- MODULE UniversalActions ----
EXTENDS Naturals
VARIABLE x
Init == (\A i, j \in 1..2 : x \in {i, j, 3}) /\ x = 3
Next == (\A i \in 1..3 : x' \in {i, 4}) /\ (\A i \in 1..8 : x' = 4)
Valid == x \in {3, 4}
====
