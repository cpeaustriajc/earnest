---- MODULE NotBoolean ----
EXTENDS Naturals, TLC
ASSUME PrintT(IF 1 THEN 2 ELSE 3)
====
