---- MODULE NextSubsetNonEnum ----
EXTENDS Naturals
VARIABLE x
Init == x = {1}
Next == x' \subseteq Nat
====
