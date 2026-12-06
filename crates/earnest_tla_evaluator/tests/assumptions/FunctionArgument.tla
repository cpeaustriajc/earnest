---- MODULE FunctionArgument ----
EXTENDS Naturals, TLC
f == (1 :> 2) @@ (3 :> 4)
ASSUME f[2] = 1
====
