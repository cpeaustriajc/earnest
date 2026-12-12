---- MODULE PartialSuccessor ----
EXTENDS Naturals
VARIABLES x,y,z
Init == x=0 /\ y=0 /\ z=0
Good == x<2 /\ x'=x+1 /\ UNCHANGED <<y,z>>
Broken == x=1 /\ x'=3
Next == Good \/ Broken
====
