---- MODULE InstInLet ----
EXTENDS Naturals, TLC
Compute(outer) ==
    LET B == INSTANCE InstBox WITH X <- outer
        C(k) == INSTANCE InstBox WITH X <- outer + k
    IN <<B!Get, C(5)!Get>>
ASSUME PrintT(<<Compute(10), LET D == INSTANCE InstBox WITH X <- 1 IN D!Get>>)
====
