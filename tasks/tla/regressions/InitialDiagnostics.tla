---- MODULE InitialDiagnostics ----
EXTENDS Naturals, TLC
VARIABLE x
Init == x \in 1..4
Bad == x = 0 /\ Assert(FALSE,"initial")
Wrong == x = "text"
Invalid == IF x = 2 THEN 1 \div 0 = 1 ELSE TRUE
Next == UNCHANGED x
====
