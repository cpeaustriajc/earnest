---- MODULE InstLocalDirect ----
EXTENDS Naturals, TLC
LOCAL INSTANCE InstBox WITH X <- 5
ASSUME PrintT(Get)
====
