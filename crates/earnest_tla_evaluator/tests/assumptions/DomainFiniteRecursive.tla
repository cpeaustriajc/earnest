---- MODULE DomainFiniteRecursive ----
EXTENDS Integers, TLC
f[n \in 1..3] == IF n = 1 THEN 1 ELSE f[n - 1]
ASSUME PrintT(f[5])
====
