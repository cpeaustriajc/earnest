---- MODULE SetDraws ----
EXTENDS Naturals, Randomization, TLC
VARIABLE x
Init == x=0
Next == x'=1
Inv == x=0 \/ /\ RandomSubset(3,(1..4) \cup (2..8)) = {3,4,8}
              /\ RandomElement(1..100000) = 98784
              /\ RandomSubset(2,(1..8) \cap (2..7)) = {4,5}
              /\ RandomElement(1..100000) = 81515
              /\ RandomSubset(4,(1..8) \ {2,3}) = {1,4,5,6}
              /\ RandomElement(1..100000) = 73059
              /\ RandomSubset(2,UNION {1..3,4..8}) = {3,7}
              /\ RandomElement(1..100000) = 44364
====
