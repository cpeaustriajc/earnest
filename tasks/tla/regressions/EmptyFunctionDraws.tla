---- MODULE EmptyFunctionDraws ----
EXTENDS TLC, Naturals, Randomization
VARIABLE x
Init == x=0
Next == x'=1
Inv == x=0 \/ /\ RandomSubset(1,[{} -> {1,2}]) = {<<>>}
              /\ RandomElement(1..100000) = 98784
              /\ RandomSubset(0,[{} -> {1,2}]) = {}
              /\ RandomElement(1..100000) = 81515
====
