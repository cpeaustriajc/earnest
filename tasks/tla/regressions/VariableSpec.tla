---- MODULE VariableSpec ----
VARIABLES switch, other
Next == UNCHANGED <<switch,other>>
Spec == other /\ [][Next]_<<switch,other>>
====
