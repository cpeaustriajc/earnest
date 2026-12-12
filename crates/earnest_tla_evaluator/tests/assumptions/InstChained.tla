---- MODULE InstChained ----
EXTENDS Naturals, TLC
A(p) == INSTANCE InstChainMid WITH P <- p
F(x, y, z) == A(x)!B(y)!Sum(z)
ASSUME PrintT(<<A(2)!B(3)!Sum(4), F(5, 6, 7)>>)
====
