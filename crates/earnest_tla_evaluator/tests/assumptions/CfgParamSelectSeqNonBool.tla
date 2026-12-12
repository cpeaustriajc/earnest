---- MODULE CfgParamSelectSeqNonBool ----
EXTENDS Naturals, Sequences, TLC
CONSTANT F(_)
ASSUME PrintT(SelectSeq(<<1>>, F))
====
