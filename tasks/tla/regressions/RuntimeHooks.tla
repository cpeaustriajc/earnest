---- MODULE RuntimeHooks ----
EXTENDS TLC, Naturals
VARIABLE x
Init == x = 0
Next == x'=(x+1)%3
Reward == IF x' > x THEN 1 ELSE 0
Tick == PrintT(<<"PERIODIC", TLCGet("level")>>) /\ FALSE
NeedsArg(a) == a
====
