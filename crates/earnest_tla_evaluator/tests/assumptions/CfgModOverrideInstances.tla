---- MODULE CfgModOverrideInstances ----
EXTENDS Naturals, TLC
Ten == 10
A == INSTANCE InstModA
B == INSTANCE InstModA
L == INSTANCE InstModLocal
ASSUME PrintT(<<A!Op, B!Op, A!Val, A!LocalVal, L!LocalVal>>)
====
