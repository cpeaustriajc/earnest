---- MODULE ChooseNone ----
EXTENDS Naturals, TLC
ASSUME PrintT(CHOOSE x \in 1..3 : x > 5)
====
