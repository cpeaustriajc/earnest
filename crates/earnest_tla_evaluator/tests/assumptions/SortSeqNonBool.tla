---- MODULE SortSeqNonBool ----
EXTENDS Sequences, Naturals, TLC
ASSUME PrintT(SortSeq(<<1, 2>>, LAMBDA a, b : a + b))
====
