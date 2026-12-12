---- MODULE Unbounded ----
EXTENDS Integers, TLC
VARIABLE x
Init == x=0
Next == x'=x+1 /\ TLCSet("exit", TLCGet("stats").traces=2)
Inv == TLCGet("config").traces=-1
====
