---- MODULE InstAdder ----
EXTENDS Naturals
CONSTANT F(_, _)
DefaultCombine(a, b) == a + b
Combine(a, b) == F(a, b)
====
