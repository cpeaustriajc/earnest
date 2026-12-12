---- MODULE InfiniteFunctions ----
EXTENDS Integers
ASSUME DOMAIN [i \in Nat |-> i] = Nat
ASSUME DOMAIN [i \in Nat, j \in STRING |-> j] = Nat \X STRING
ASSUME DOMAIN [[i \in Nat |-> i] EXCEPT ![1] = @ + 1] = Nat
ASSUME [i \in Nat |-> [j \in Nat |-> i + j]][2][3] = 5
ASSUME [[i \in Nat |-> [j \in Nat |-> i + j]] EXCEPT ![2] = 9][2] = 9
ASSUME [[i \in {0} |-> [j \in Nat |-> i + j]] EXCEPT ![0] = @[1]][0] = 1
ASSUME [[i \in Nat |-> [j \in Nat |-> i + j]]
        EXCEPT ![2][3] = @ + 2, ![3][2] = @ + 9, ![2][3] = @ * 2][2][3] = 14
====
