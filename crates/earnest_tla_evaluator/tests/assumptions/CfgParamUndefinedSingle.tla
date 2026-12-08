---- MODULE CfgParamUndefinedSingle ----
EXTENDS Naturals, TLC
CONSTANT F(_)
ASSUME PrintT(F(99))
====
