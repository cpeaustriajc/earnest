---- MODULE PowerDraws ----
EXTENDS Naturals, Randomization, TLC
VARIABLE x
Init == x=0
Next == x'=1
Inv == x=0 \/ /\ RandomSubset(4, SUBSET {5,1,3,2}) = {{},{3,5},{1,2,3},{1,2,3,5}}
              /\ RandomSetOfSubsets(3,2,1..5) = {{4},{1,2,4,5},{2,3,4,5}}
              /\ RandomElement(1..100000) = 16808
              /\ RandomSetOfSubsets(2,0,1..3) = {{}}
              /\ RandomSetOfSubsets(4,3,1..3) = {{1,2,3}}
              /\ RandomElement(1..100000) = 66179
====
