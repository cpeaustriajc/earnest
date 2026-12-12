---- MODULE UnchangedForms ----
EXTENDS Naturals
VARIABLES x, y
vars == <<x, y>>
Init == x = 0 /\ y = 0
Next ==
    \/ (x = 0 /\ x' = 1 /\ UNCHANGED y /\ UNCHANGED <<>>)
    \/ (x = 1 /\ x' = 2 /\ UNCHANGED <<y>>)
    \/ (x = 2 /\ UNCHANGED vars /\ UNCHANGED (x * 0))
    \/ (x = 0 /\ x' = 1 /\ UNCHANGED x /\ UNCHANGED y)
====
