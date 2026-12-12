---- MODULE WorkerRegisters ----
EXTENDS TLC
VARIABLE x
Init == /\ x = FALSE
        /\ TLCSet(5, {1})
        /\ TLCSet(0, 2)
        /\ TLCSet("s:key", TRUE)
Next == /\ x' = TRUE
        /\ TLCSet(0, 3)
Inv == /\ DOMAIN TLCGet("all") = {0, 5}
       /\ TLCGet("all")[5] = <<{1}>>
       /\ TLCGet("all")[0][1] = IF x THEN 3 ELSE 2
       /\ TLCGet("all:named") = ("s:key" :> <<TRUE>>)
Post == TLCGet("all") = ((0 :> <<3>>) @@ (5 :> <<{1}>>))
====
