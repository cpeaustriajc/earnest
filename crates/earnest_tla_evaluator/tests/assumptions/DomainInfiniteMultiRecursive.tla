---- MODULE DomainInfiniteMultiRecursive ----
EXTENDS Integers, TLC
f[a \in Nat, b \in Nat] == IF a = 0 THEN b ELSE f[0, b]
ASSUME PrintT(f[1, -1])
====
