---- MODULE InvariantReplay ----
EXTENDS Naturals, TLC
VARIABLE x
Init == x=0
Single == x'=1
Branching == x' \in {1,2}
Compare == x=0 \/ x="a"
Divide == x=0 \/ (1 \div 0)=0
Check == x=0 \/ Assert(FALSE,"test")
Membership == x=0 \/ x \in {{}}
FirstOnly == x#1 \/ x="a"
====
