---- MODULE ProofAxiom ----
AXIOM Reflexivity == \A n : n = n
ASSUME TRUE
VARIABLE x
Init == x = 0
Next == x' = 1
====
