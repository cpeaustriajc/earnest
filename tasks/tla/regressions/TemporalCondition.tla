---- MODULE TemporalCondition ----
VARIABLE x
Init == x = 0
Next == x' = 1
Spec == Init /\ [][Next]_x /\ WF_x(Next)
WillChange == <>(x = 1)
Good == IF WillChange THEN TRUE ELSE FALSE
Bad == IF WillChange THEN FALSE ELSE TRUE
====
