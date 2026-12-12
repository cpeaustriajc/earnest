---- MODULE Branches ----
EXTENDS Naturals
VARIABLE x
Init == x=0
Next == x'=1
Spec == Init /\ [][Next]_x /\ WF_x(Next)
Safe == [](IF x=0 THEN <>(x=1) ELSE [](x=1))
Lazy == [](IF x=0 THEN <>(x=1) ELSE [](1 \div x = 1))
Guard == IF <>(x=1) THEN TRUE ELSE FALSE
Switch == [](CASE x=0 -> <>(x=1) [] OTHER -> [](x=1))
Wrong == [](CASE x=0 -> <>(x=1) [] OTHER -> <>(x=0))
Partial == [](CASE x=0 -> <>(x=1))
Cover == [](CASE x=0 -> <>(x=1) [] x=1 -> [](x=1))
====
