---- MODULE CfgParamWrongArityTwo ----
EXTENDS Naturals, TLC
CONSTANT F(_, _)
ASSUME PrintT(F(1, 2))
====
