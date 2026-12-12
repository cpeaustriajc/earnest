---- MODULE LiveStats ----
EXTENDS Naturals, TLC
VARIABLE x
Stats == TLCGet("stats")
ASSUME Stats.initial = 0 /\ Stats.queue = 0 /\ Stats.worker = 0
ASSUME Stats.diameter = 1 /\ Stats.duration \in Nat
Init == x = 0 /\ Stats.generated = 0 /\ TLCGet("distinct") = 0
Next == /\ x' = (x + 1) % 3
        /\ Stats.queue = 0 /\ Stats.initial = 1
        /\ Stats.generated = x + 1 /\ Stats.distinct = x + 1
        /\ Stats.diameter = x + 1 /\ TLCGet("duration") \in Nat
Inv == /\ Stats.distinct = x + 1 /\ Stats.generated = x + 1
       /\ Stats.queue = (IF x = 0 THEN 1 ELSE 0)
Post == Stats.generated = 4 /\ Stats.distinct = 3 /\ Stats.diameter = 3
====
