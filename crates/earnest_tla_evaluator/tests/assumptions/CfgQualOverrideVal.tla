---- MODULE CfgQualOverrideVal ----
EXTENDS Naturals, TLC
A == INSTANCE InstModA
B == INSTANCE InstModA
ASSUME PrintT(<<A!Op, A!Val, B!Op, B!Val>>)
====
