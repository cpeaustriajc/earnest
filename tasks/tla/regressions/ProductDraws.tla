---- MODULE ProductDraws ----
EXTENDS TLC, Naturals, FiniteSets, Randomization
VARIABLE x
Init == x=0
Next == x'=1
Huge == [1..100 -> {0,1}]
Valid(S) == Cardinality(S)=2 /\ S \subseteq Huge
Inv == x=0 \/ /\ RandomSubset(3,[b:1..5,a:1..3]) =
                 {[b |-> 1,a |-> 3],[b |-> 2,a |-> 2],[b |-> 4,a |-> 1]}
              /\ RandomSubset(3,[1..3 -> 1..20]) = {<<7,19,7>>,<<17,8,11>>,<<19,7,6>>}
              /\ RandomSubset(2,(1..50000) \X (1..50000)) = {<<31713,19310>>,<<44617,43527>>}
              /\ Valid(RandomSubset(2,Huge))
====
