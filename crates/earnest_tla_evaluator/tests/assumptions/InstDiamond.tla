---- MODULE InstDiamond ----
EXTENDS Naturals, InstShared, TLC
I == INSTANCE InstShared WITH K <- 10
ASSUME PrintT(<<SharedGet, I!SharedGet>>)
====
