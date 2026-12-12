---- MODULE PartialActions ----
EXTENDS TLC
VARIABLES x,y
Init == x=0 /\ y=0
Step == x'=1
Indirect == Step
Bad(i) == x'=i
Quantified == \E i \in {1,2}: Bad(i)
Branches(i) == x'=i \/ x'=0
Grouped == Branches(1) \/ FALSE
Display == [source |-> TLCGet("action").name, target |-> TLCGet("action")'.name]
====
