---- MODULE FairPair ----
EXTENDS TLC
CONSTANTS left, right
Pair == {left, right}
Swap == Permutations(Pair)
VARIABLE current
Init == current \in Pair
Next == current' \in Pair
Spec == Init /\ [][Next]_current /\ WF_current(Next)
Both == \A item \in Pair : []<>(current = item)
====
