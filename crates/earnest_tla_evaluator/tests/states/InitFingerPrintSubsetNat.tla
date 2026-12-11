---- MODULE InitFingerPrintSubsetNat ----
EXTENDS Naturals
VARIABLE x
Init == x = SUBSET Nat
Next == UNCHANGED x
====
