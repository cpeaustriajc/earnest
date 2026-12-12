---- MODULE Repeated ----
EXTENDS TLC, TLCExt, Sequences
VARIABLE x
Init == x = 0
Next == UNCHANGED x
Inv == Len(Trace) = TLCGet("level")
====
