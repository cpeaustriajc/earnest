---- MODULE DomainNormalization ----
EXTENDS TLCExt
ASSUME [i \in {1, "a"} |-> i][1] = 1
ASSUME [[i \in {1, "a"} |-> i] EXCEPT ![1] = 2][1] = 2
ASSUME AssertError("Attempted to compare string \"a\" with non-string:\n1",
                   1 \in DOMAIN [i \in {1, "a"} |-> i])
====
