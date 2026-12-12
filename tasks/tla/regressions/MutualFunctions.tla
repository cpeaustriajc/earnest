---- MODULE MutualFunctions ----
EXTENDS Naturals
RECURSIVE Even
Odd[n \in Nat] == IF n = 0 THEN FALSE ELSE Even[n - 1]
Even[n \in Nat] == IF n = 0 THEN TRUE ELSE Odd[n - 1]
ASSUME \A i \in 0..5 : Even[i] = ~Odd[i]
ASSUME Odd[3] /\ Even[4]
====
