---- MODULE CfgModOverrideExtends ----
EXTENDS Naturals, InstModA, TLC
Ten == 10
ASSUME PrintT(<<Op, Val, LocalVal>>)
====
