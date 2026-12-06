---- MODULE Strings ----
EXTENDS Naturals, TLC
ASSUME PrintT({"zq", "aq", "mq"})
ASSUME PrintT([fz |-> 1, fa |-> 2])
ASSUME PrintT({[fz |-> 1], [fa |-> 1]})
ASSUME PrintT("fa" = "fa")
ASSUME PrintT({"fa", "zq"})
ASSUME PrintT("a\tb")
====
