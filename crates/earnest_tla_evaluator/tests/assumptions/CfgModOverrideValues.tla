---- MODULE CfgModOverrideValues ----
EXTENDS Naturals, TLC
Op == 1
A == INSTANCE InstModA
ASSUME PrintT(<<Op, A!Op, A!Val, A!F(1)>>)
====
