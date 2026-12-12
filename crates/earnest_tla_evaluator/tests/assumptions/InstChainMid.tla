---- MODULE InstChainMid ----
EXTENDS Naturals
CONSTANT P
B(q) == INSTANCE InstChainInner WITH Base <- P * 10 + q
====
