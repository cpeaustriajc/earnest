---- MODULE CfgModOverridePrecedenceExtends ----
EXTENDS Naturals, InstModA, TLC
Ten == 10
Twenty == 20
ASSUME PrintT(<<Op, Val>>)
====
