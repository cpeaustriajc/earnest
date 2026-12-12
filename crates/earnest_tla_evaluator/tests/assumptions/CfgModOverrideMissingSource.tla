---- MODULE CfgModOverrideMissingSource ----
EXTENDS TLC
Ten == 10
A == INSTANCE InstModA
ASSUME PrintT(A!Op)
====
