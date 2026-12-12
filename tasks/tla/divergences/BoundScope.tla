---- MODULE BoundScope ----
VARIABLE flag
Pair == INSTANCE PairScope WITH left <- flag, right <- flag
Init == flag = FALSE
Next == flag' = ~flag
SameWitness == Pair!Direct /\ Pair!Indirect /\ ~Pair!Can(Pair!Separate)
====
