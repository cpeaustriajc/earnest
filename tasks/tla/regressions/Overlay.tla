---- MODULE Overlay ----
EXTENDS Integers
ASSUME [[i \in {0} |-> [j \in Nat |-> 0]] EXCEPT ![0][1] = 7, ![0] = @[1]][0] = 7
ASSUME [[i \in Nat |-> i+2] EXCEPT ![3] = [j \in Int |-> @+j], ![3][6] = 44][3][7] = 12
ASSUME [[i \in Int |-> [a |-> i,b |-> 0]] EXCEPT ![1].b = 22, ![1].a = @+7][1] = [a |-> 8,b |-> 22]
====
