---- MODULE ActionContext ----
EXTENDS TLC, TLCExt
VARIABLE position
Init == position = 0
Move(item) == position' = item
Forward(item) == Move(item)
Next == \E item \in {1, 2}: Forward(item)
Spec == Init /\ [][Next]_position
Inv == position = 0
Post == \E edge \in CounterExample.action:
          /\ edge[2] = [name |-> "Move", parameters |-> <<"item">>,
                        context |-> [item |-> 1],
                        location |-> [module |-> "ActionContext", beginLine |-> 5,
                                      endLine |-> 5, beginColumn |-> 15, endColumn |-> 30]]
          /\ edge[3][2].position = 1
====
