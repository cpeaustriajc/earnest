---- MODULE ParamState ----
EXTENDS Naturals
VARIABLES a, b
C(v) == INSTANCE InstCounter WITH Limit <- 1, c <- v
Init == C(a)!Init /\ C(b)!Init
Next == (C(a)!Step /\ C(b)!Stutter) \/ (C(b)!Step /\ C(a)!Stutter)
====
