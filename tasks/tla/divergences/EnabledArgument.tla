---- MODULE EnabledArgument ----
VARIABLE x
Init == x = FALSE
Next == UNCHANGED x
Apply(Op(_)) == Op(x' = x)
Direct == ENABLED (x' = x)
Indirect == Apply(ENABLED)
====
