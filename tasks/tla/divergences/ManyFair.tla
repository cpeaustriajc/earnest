---- MODULE ManyFair ----
EXTENDS Naturals
VARIABLE x
Next == x' \in BOOLEAN
Spec == /\ x = FALSE
        /\ [][Next]_x
        /\ \A i \in 1..33 : SF_x(Next)
Both == []<>(x = FALSE) /\ []<>(x = TRUE)
Settles == <>[](x = TRUE)
====
