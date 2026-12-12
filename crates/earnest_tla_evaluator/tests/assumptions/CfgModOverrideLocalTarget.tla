---- MODULE CfgModOverrideLocalTarget ----
EXTENDS InstLocalTargetMod, TLC
A == INSTANCE InstModA
ASSUME PrintT(A!Op)
====
