---- MODULE ConstOverride ----
EXTENDS Naturals
CONSTANT C, K, F(_)
VARIABLE x
MyC == 40
G(a) == a + 2
Init == x = C + K
Next == x < 44 /\ x' = F(x)
====
