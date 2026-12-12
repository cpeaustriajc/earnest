---- MODULE CfgParamUndefinedMulti ----
EXTENDS Naturals, TLC
CONSTANT G(_, _)
ASSUME PrintT(G(9, 8))
====
