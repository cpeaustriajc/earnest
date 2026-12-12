---- MODULE EnMain ----
EXTENDS Naturals
VARIABLES x, active
E == INSTANCE InstEnabledMod WITH c <- x
Init == x = 0 /\ active = TRUE
Next ==
    \/ (E!Step /\ active' = E!CanStep)
    \/ (~E!CanStep /\ active /\ active' = FALSE /\ UNCHANGED x)
====
