---- MODULE InstHigherOrderError ----
EXTENDS Sequences, TLC
A == INSTANCE InstBadMod
ASSUME PrintT(SelectSeq(<<1>>, A!Bad))
====
