---- MODULE CfgModOverrideArity ----
EXTENDS TLC
Zero == 0
A == INSTANCE InstModA
ASSUME PrintT(A!F(1))
====
