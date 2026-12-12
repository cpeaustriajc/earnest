---- MODULE QualifiedBody ----
EXTENDS OriginalBody
B == INSTANCE OriginalBody
Init == x = FALSE
Next == Step
Always == TRUE
Both == LET C == INSTANCE OriginalBody IN C!Step \/ x' = TRUE
Inv == /\ Read
       /\ Through
       /\ B!Through
       /\ B!Read = x
       /\ LET C == INSTANCE OriginalBody IN C!Read = x
       /\ ~x
====
