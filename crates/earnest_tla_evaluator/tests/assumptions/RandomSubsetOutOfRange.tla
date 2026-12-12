---- MODULE RandomSubsetOutOfRange ----
EXTENDS Randomization, Naturals, TLC
ASSUME PrintT(RandomSubset(5, 1..2))
====
