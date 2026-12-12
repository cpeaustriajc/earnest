---- MODULE History ----
EXTENDS Naturals, Sequences, TLCExt
VARIABLES root, x
Init == root \in {1, 2} /\ x = 0
Next == x < 3 /\ x' = Len(Trace) /\ UNCHANGED root
HistoryOK == /\ Len(Trace) = x + 1
             /\ \A i \in 1..Len(Trace) : Trace[i] = [root |-> root, x |-> i - 1]
Stop == root = 1 \/ x < 3
Alias == [x |-> x, history |-> Trace]
====
