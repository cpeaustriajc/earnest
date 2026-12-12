---- MODULE InstExprState ----
EXTENDS Naturals
VARIABLES a, b
Sum == INSTANCE InstExprHelper WITH v <- a + b
Pair == INSTANCE InstExprHelper WITH v <- <<a, b>>
Init == a = 0 /\ b = 0 /\ Sum!InitZero
Next ==
    \/ (a' \in 0..2 /\ b' \in 0..1 /\ Sum!Step)
    \/ (a + b = 2 /\ Pair!Keep)
====
