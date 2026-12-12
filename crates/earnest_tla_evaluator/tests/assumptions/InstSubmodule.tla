---- MODULE InstSubmodule ----
EXTENDS Naturals, TLC
Offset == 5
---- MODULE Inner ----
EXTENDS Naturals
CONSTANT X
Val == X + Offset
====
I == INSTANCE Inner WITH X <- 10
J(p) == INSTANCE Inner WITH X <- p
ASSUME PrintT(<<I!Val, J(20)!Val>>)
====
