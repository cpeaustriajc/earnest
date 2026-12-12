---- MODULE SelectSeqNonSeq ----
EXTENDS Sequences, TLC
ASSUME PrintT(SelectSeq(1, LAMBDA x : TRUE))
====
