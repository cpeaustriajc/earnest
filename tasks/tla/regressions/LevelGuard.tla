---- MODULE LevelGuard ----
EXTENDS TLC
VARIABLE x
Init == x=0
Next == UNCHANGED x
P == IF TLCGet("level")=1 THEN <>(x=1) ELSE <>(x=0)
====
