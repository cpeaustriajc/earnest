---- MODULE InstSpec ----
EXTENDS Naturals
VARIABLE x
C == INSTANCE InstCounter WITH Limit <- 2, c <- x
Spec == C!Spec
====
