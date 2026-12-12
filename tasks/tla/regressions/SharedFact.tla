---- MODULE SharedFact ----
EXTENDS FactBridge
VARIABLE flag
Other == INSTANCE FactBridge WITH B <- 3
Init == flag = FALSE
Next == flag' = ~flag
Spec == Init /\ [][Next]_flag
ASSUME Other!Fact!1 = 3
ASSUME Fact!1 = 4
Good == Fact
Prop == []<>(flag \/ ~flag) /\ Good
====
