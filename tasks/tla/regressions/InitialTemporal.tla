---- MODULE InitialTemporal ----
EXTENDS Naturals, TLC
VARIABLE x
Init == x \in {0,1}
Next == x'=2
Spec == Init /\ [][Next]_x
Bad == <>((x=0) \/ ~ENABLED (x' > x))
Guarded == <>(IF x=1 THEN TRUE ELSE x=0)
Invariant == x < 2
NoAssignment == ~ENABLED (x' > x)
====
