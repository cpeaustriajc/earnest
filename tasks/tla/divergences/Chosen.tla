---- MODULE Chosen ----
EXTENDS TLC
CONSTANTS a, b
S == {a, b}
Swap == Permutations(S)
VARIABLE x
First == CHOOSE v \in S : TRUE
Other == CHOOSE v \in S \ {First} : TRUE
Next == IF x \in S THEN x' = (IF x = Other THEN 1 ELSE 2) ELSE x' \in S
Spec == x \in S /\ [][Next]_x /\ WF_x(Next)
Visit == []<>(x = 2)
====
