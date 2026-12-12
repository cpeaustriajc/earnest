---- MODULE SpecDetails ----
EXTENDS TLC
VARIABLE position
Init == position = 0
Next == UNCHANGED position
Inv == position = 0
Post == LET details == TLCGet("spec") IN
    /\ details.variables = {[name |-> "position", location |->
        [module |-> "SpecDetails", beginLine |-> 3, endLine |-> 3,
         beginColumn |-> 10, endColumn |-> 17]]}
    /\ {item.name : item \in details.inits} = {"Init"}
    /\ {item.name : item \in details.actions} = {"Next"}
    /\ {item.name : item \in details.invariants} = {"Inv"}
    /\ details.temporals = {}
====
