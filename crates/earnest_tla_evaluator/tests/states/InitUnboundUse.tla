---- MODULE InitUnboundUse ----
EXTENDS Naturals
VARIABLES x, y
Init == y = x + 1 /\ x = 1
Next == UNCHANGED <<x, y>>
====
