---- MODULE InstEnabledMod ----
EXTENDS Naturals
VARIABLE c
Step == c < 1 /\ c' = c + 1
CanStep == ENABLED Step
====
