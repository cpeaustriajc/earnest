---- MODULE LetOverride ----
EXTENDS OriginalBody
Named == INSTANCE OriginalBody
Always == TRUE
Init == x = FALSE
Next == x' = ~x
Scope == /\ Read /\ Through /\ Named!Read /\ Named!Through
         /\ LET Inner == INSTANCE OriginalBody
            IN Inner!Read = x /\ Inner!Through
Original == LET Inner == INSTANCE OriginalBody IN Inner!Read
====
