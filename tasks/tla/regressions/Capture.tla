---- MODULE Capture ----
EXTENDS Integers
VARIABLE x
Init == x = 0
Hold == [[i \in {0} |-> 0] EXCEPT ![0] = [j \in {0} |-> x], ![0] = (@[0])'][0]
Next == x = 0 /\ x' = 1 /\ Hold = 0
Inv == x = 0
====
