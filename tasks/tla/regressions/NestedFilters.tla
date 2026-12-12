---- MODULE NestedFilters ----
EXTENDS Integers, Sequences
Positive == {n \in Int : n > 0}
ASSUME 0 \notin Positive
ASSUME <<1, 2>> \in Seq({n \in Int : n > 0})
ASSUME <<1, 0>> \notin Seq({n \in Int : n > 0})
ASSUME <<1, 0>> \in {n \in Int : n > 0} \X Nat
ASSUME LET Range == [flag : BOOLEAN, f : [{1,2} -> {n \in Int : n > 0}]]
       IN /\ [flag |-> FALSE, f |-> <<1,2>>] \in Range
          /\ [flag |-> FALSE, f |-> <<1,0>>] \notin Range
          /\ [flag : BOOLEAN, f : [{1,2} -> {1,2}]] \subseteq Range
ASSUME LET Fields == [one |-> [n \in Int |-> n], two |-> [i, j \in Int |-> i + j]]
       IN Fields.two[2, 3] = 5
====
