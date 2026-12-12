---- MODULE FilteredMembership ----
EXTENDS Integers
ASSUME 2 \in {n \in Nat : n > 1}
ASSUME -1 \notin {n \in Nat : 1 \div (n + 1) = 0}
ASSUME <<1, 2>> \in {<<i, j>> \in Int \X Int : i < j}
ASSUME {1, 2, 3} \cap {n \in Int : n > 1} = {2, 3}
ASSUME {1, 2, 3} \ {n \in Int : n > 1} = {1}
ASSUME ~({0, 1} \subseteq {n \in Nat : n = 0})
====
