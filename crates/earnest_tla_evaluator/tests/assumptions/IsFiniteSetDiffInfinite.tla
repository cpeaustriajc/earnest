---- MODULE IsFiniteSetDiffInfinite ----
EXTENDS FiniteSets, Naturals, TLC
ASSUME PrintT(IsFiniteSet(Nat \ {1}))
====
