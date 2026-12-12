---- MODULE DomainInfiniteRecursive ----
EXTENDS Integers, TLC
f[n \in Nat] == IF n = 0 THEN 1 ELSE f[n - 1]
ASSUME PrintT(f[-1])
====
