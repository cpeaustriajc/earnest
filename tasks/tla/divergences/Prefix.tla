---- MODULE Prefix ----
EXTENDS Naturals, Sequences, TLCExt
VARIABLE x
Init == x = 0
Next == x < 3 /\ x' = Len(Trace)
Valid == Len(Trace) = x + 1
====
