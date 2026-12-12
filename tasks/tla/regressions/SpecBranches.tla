---- MODULE SpecBranches ----
EXTENDS TLC, Naturals, FiniteSets
VARIABLE x
Init == x=0
Pair(n) == x'=n \/ x'=n+1
Forward(n) == Pair(n)
Next == \/ Forward(1)
        \/ \E i \in {1,2}: Pair(i)
        \/ Pair(x)
Actions == TLCGet("spec").actions
ASSUME Cardinality(Actions)=5
ASSUME \A a \in Actions:
       /\ a.name="Pair"
       /\ IF a.location.beginLine=5
             THEN /\ a.parameters = <<"n">>
                  /\ a.context.n \in {1,2}
                  /\ <<a.location.beginColumn,a.location.endColumn>> \in {<<12,15>>,<<20,25>>}
             ELSE /\ a.location.beginLine=9
                  /\ a.location.beginColumn=12
                  /\ a.location.endColumn=18
                  /\ DOMAIN a={"name","location"}
Bound == x<=3
Inv == x=0 \/ TLCGet("action") \in Actions
====
