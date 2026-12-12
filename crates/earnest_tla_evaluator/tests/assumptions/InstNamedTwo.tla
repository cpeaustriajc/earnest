---- MODULE InstNamedTwo ----
EXTENDS Naturals, TLC
I1 == INSTANCE InstBox WITH X <- 10
I2 == INSTANCE InstBox WITH X <- 20
ASSUME PrintT(<<I1!Get, I2!Get>>)
====
