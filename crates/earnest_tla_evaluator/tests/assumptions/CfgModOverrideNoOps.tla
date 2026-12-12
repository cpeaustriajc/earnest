---- MODULE CfgModOverrideNoOps ----
EXTENDS TLC
A == INSTANCE InstModA
ASSUME PrintT(A!Op)
====
