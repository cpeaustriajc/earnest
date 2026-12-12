---- MODULE DomainFiniteMultiRecursive ----
EXTENDS Integers, TLC
f[a \in 1..2, b \in 1..2] == IF a = 1 THEN b ELSE f[1, b]
ASSUME PrintT(f[1, 5])
====
