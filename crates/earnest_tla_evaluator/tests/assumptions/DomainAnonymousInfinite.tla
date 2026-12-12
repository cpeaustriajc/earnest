---- MODULE DomainAnonymousInfinite ----
EXTENDS Integers, TLC
ASSUME PrintT(([n \in Nat |-> n])[-1])
====
