---- MODULE SpecBounds ----
EXTENDS TLC, Naturals, FiniteSets
VARIABLE x
Init == ((x=0))
Pair(i,j) == x'=i+j
Next == \E i \in 1..2, j \in {0,3}: Pair(i,j)
Base == Init /\ [][Next]_x
Spec == Base /\ WF_x(Next)
Direct == Init /\ [][Next]_x /\ WF_x(Next) /\ SF_x(Next)
Fair == WF_x(Next)
Named == Base /\ Fair
ASSUME {<<a.location.beginColumn,a.location.endColumn>> : a \in TLCGet("spec").inits} = {<<11,13>>}
Actions == TLCGet("spec").actions
Premises == TLCGet("spec").temporals
ASSUME Cardinality(Actions)=4
ASSUME {a.context : a \in Actions} = [i:1..2,j:{0,3}]
ASSUME \A a \in Actions: a.name="Pair" /\ a.parameters = <<"i","j">>
ASSUME {a.name : a \in Premises} = {"UnnamedAction"}
Lines == {<<a.location.beginLine,a.location.beginColumn,a.location.endColumn>> : a \in Premises}
One == Lines = {<<8,17,26>>}
Two == Lines = {<<9,33,42>>,<<9,47,56>>}
AliasCheck == Lines = {<<10,9,18>>}
====
