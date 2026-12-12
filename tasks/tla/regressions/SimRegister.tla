---- MODULE SimRegister ----
EXTENDS Naturals,TLC
VARIABLE x
Init == x=0
Next == x' \in 1..2 /\ (x'=1 \/ TLCGet(0)=1)
Inv == TLCSet(0,x) /\ x#2
====
