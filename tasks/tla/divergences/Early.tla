---- MODULE Early ----
EXTENDS TLC, TLCExt
VARIABLE x
Init == x=0
Next == TLCDefer(PrintT(x')) /\ x' \in {1,2}
Allowed == x # 1
====
