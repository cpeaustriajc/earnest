---- MODULE Coverage ----
EXTENDS Naturals
VARIABLE x
Next == x'=1
Base == x=0 /\ [][Next]_x
Fair == Base /\ WF_x(Next)
Covered == CASE <>(x=1) -> TRUE [] [](x=0) -> TRUE
Partial == CASE <>(x=1) -> TRUE
Premise == Base /\ Partial
Complete == Fair /\ Partial
Safe == [](x=x)
Masked == Partial \/ [](x=0)
Hidden == (IF <>(x=1) THEN TRUE ELSE 1 \div x = 1) \/ [](x=0)
Late == CASE <>(x=1) -> TRUE [] x=1 -> FALSE
Invalid == CASE <>(x=1) -> TRUE [] 1 \div x = 1 -> [](x=1) [] OTHER -> TRUE
Nested == IF <>(x=1) THEN TRUE ELSE [](1 \div x = 1)
Temporal == CASE <>(x=1) -> TRUE [] OTHER -> [](1 \div x = 1)
Violated == CASE <>(x=1) -> FALSE [] [](x=0) -> TRUE
====
