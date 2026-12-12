---- MODULE SimHistory ----
EXTENDS TLC, TLCExt, Naturals, Sequences
VARIABLE x
Init == x = 0
Inc(n) == /\ (IF x = 0 THEN TRUE ELSE TLCGet(42) = x)
          /\ x' = x+n
          /\ TLCDefer(TLCSet(42,x'))
Next == \/ Inc(1)
        \/ Inc(2)
Inv == /\ Trace[1]._action.name = "Init"
       /\ Trace[Len(Trace)].x = x
       /\ \A i \in 2..Len(Trace) :
             /\ Trace[i]._action.name = "Inc"
             /\ Trace[i]._action.location.beginLine = 5
             /\ Trace[i]._action.parameters = <<"n">>
             /\ Trace[i].x = Trace[i-1].x + Trace[i]._action.context.n
====
