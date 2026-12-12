---- MODULE NamedTheorems ----
VARIABLE flag
Init == flag = FALSE
Next == flag' = ~flag
Spec == Init /\ [][Next]_flag /\ WF_flag(Next)
THEOREM Reaches == Spec => <>flag
THEOREM Alternates == Spec => []<>(~flag)
THEOREM Stuck == Spec => [](flag = FALSE)
THEOREM Unrelated == []flag
Both == Reaches /\ Alternates
====
