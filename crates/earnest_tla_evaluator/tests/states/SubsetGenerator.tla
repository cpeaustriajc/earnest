---- MODULE SubsetGenerator ----
EXTENDS Naturals
VARIABLES s
Init == s \subseteq {1, 2}
Next == s' \subseteq s /\ s' # s
====
