---- MODULE CaseNone ----
EXTENDS Naturals, TLC
ASSUME PrintT(CASE 1 > 2 -> 1 [] 3 > 4 -> 2)
====
