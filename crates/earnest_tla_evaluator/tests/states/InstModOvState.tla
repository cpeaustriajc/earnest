---- MODULE InstModOvState ----
EXTENDS Naturals
VARIABLES x, y
Two == 2
Op == 10
H == INSTANCE InstOvHelper
Init == H!Init /\ y = Op
Next == H!Step /\ UNCHANGED y
====
