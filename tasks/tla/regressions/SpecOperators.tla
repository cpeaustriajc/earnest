---- MODULE SpecOperators ----
EXTENDS TLC
VARIABLE x
Members(a,b) == {a,b,7}
a .. b == Members(a,b)
Init == x=0
Step(i) == x'=i
Next == \E i \in 1..3: Step(i)
ASSUME {a.context.i : a \in TLCGet("spec").actions} = {1,3,7}
====
