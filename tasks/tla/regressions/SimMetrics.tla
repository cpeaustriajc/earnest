---- MODULE SimMetrics ----
EXTENDS Naturals, TLC
VARIABLE x
Init == x=0 /\ TLCGet("action").name = "UnnamedAction"
Inc(n) == /\ x'=x+n
          /\ TLCGet("action").name = (IF x=0 THEN "Init" ELSE "Inc")
          /\ TLCGet("action")'.context.n = n
Next == \/ Inc(1)
        \/ Inc(2)
Stats == TLCGet("stats")
Inv == /\ Stats.traces = TLCGet("diameter")
       /\ Stats.behavior.id = Stats.traces
       /\ Stats.levelmean = (IF Stats.traces < 2 THEN 0 ELSE 3)
       /\ Stats.levelvariance = 0
       /\ IF x = 0 THEN TLCGet("action").name = "Init" /\ Stats.generated=1
                    ELSE /\ TLCGet("action").name = "Inc"
                         /\ Stats.behavior.actions.Inc + 1 = TLCGet("level")
                         /\ Stats.generated = 3 * (Stats.traces-1) + TLCGet("level")
====
