---- MODULE Registers ----
EXTENDS TLC
VARIABLE x
Init == x = 0 /\ TLCSet("s:k",7)
Next == UNCHANGED x
Post == PrintT(TLCGet("all:named")) /\ TLCGet("all:named") = ("s:k" :> <<7>>)
====
