---- MODULE InstSibling ----
EXTENDS Naturals, TLC
I == INSTANCE InstSiblingHelper WITH X <- 10
ASSUME PrintT(I!Val)
====
---- MODULE InstSiblingHelper ----
EXTENDS Naturals
CONSTANT X
Val == X + 1
====
