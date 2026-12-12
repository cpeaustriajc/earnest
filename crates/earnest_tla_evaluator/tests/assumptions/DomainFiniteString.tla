---- MODULE DomainFiniteString ----
EXTENDS TLC
f[s \in {"a", "b"}] == s
ASSUME PrintT(f["c"])
====
