---- MODULE CfgModOverridePrecedence ----
EXTENDS Naturals, TLC
Ten == 10
Twenty == 20
Op == 3
A == INSTANCE InstModA
B == INSTANCE InstModB
ASSUME PrintT(<<Op, A!Op, B!Op>>)
====
