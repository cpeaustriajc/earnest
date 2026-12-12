---- MODULE CfgParamConst ----
EXTENDS Naturals, Sequences, TLC
CONSTANT F(_), G(_, _), D(_), S(_)
ASSUME PrintT(<<F(1), F(2), G(1, "a"), SelectSeq(<<1, 2>>, F), D(1), S(99)>>)
====
