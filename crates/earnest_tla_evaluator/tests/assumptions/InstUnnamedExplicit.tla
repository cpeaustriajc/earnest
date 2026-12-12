---- MODULE InstUnnamedExplicit ----
EXTENDS Naturals, TLC
INSTANCE InstBox WITH X <- 10
ASSUME PrintT(Get)
====
