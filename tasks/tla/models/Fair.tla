---- MODULE Fair ----
VARIABLE x
Init == x = 0
Toggle == (x = 0 /\ x' = 1) \/ (x = 1 /\ x' = 0)
Finish == x = 1 /\ x' = 2
Next == Toggle \/ Finish \/ (x = 2 /\ UNCHANGED x)
Base == Init /\ [][Next]_x
Weak == Base /\ WF_x(Toggle) /\ WF_x(Finish)
Strong == Base /\ WF_x(Toggle) /\ SF_x(Finish)
Done == <>(x = 2)
Forever == <>[](x = 2)
Often == []<>(x = 1)
Leads == (x = 0) ~> (x = 2)
====
