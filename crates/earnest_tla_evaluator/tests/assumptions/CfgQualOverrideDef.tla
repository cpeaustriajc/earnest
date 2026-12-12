---- MODULE CfgQualOverrideDef ----
EXTENDS Naturals, TLC
Ten == 10
A == INSTANCE InstModA
B == INSTANCE InstModA
ASSUME PrintT(<<A!Op, A!Val, B!Op, B!Val>>)
====
