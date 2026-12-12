---- MODULE TwoCounters ----
EXTENDS Naturals
VARIABLES a, b
C1 == INSTANCE InstCounter WITH Limit <- 1, c <- a
C2 == INSTANCE InstCounter WITH Limit <- 2, c <- b
Init == C1!Init /\ C2!Init
Next == (C1!Step /\ C2!Stutter) \/ (C2!Step /\ C1!Stutter)
====
