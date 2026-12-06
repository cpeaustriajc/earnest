---- MODULE PrintDifferenceUnion ----
EXTENDS Integers, Sequences, FiniteSets, TLC
ASSUME PrintT((Nat \ {1}) \cup STRING)
====
