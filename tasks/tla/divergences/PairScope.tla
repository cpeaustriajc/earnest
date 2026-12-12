---- MODULE PairScope ----
VARIABLES left, right
Separate == left' = FALSE /\ right' = TRUE
Can(step) == ENABLED step
Direct == ENABLED Separate
Indirect == Can(Separate)
====
