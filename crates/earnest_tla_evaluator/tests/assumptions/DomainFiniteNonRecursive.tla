---- MODULE DomainFiniteNonRecursive ----
EXTENDS Integers, TLC
f[n \in 1..3] == n
ASSUME PrintT(f[5])
====
