---- MODULE MixedDraw ----
EXTENDS TLC, Naturals, Randomization
VARIABLE x
Init == x = <<RandomSubset(1,1..10), RandomElement(0..99)>>
Rounded == x = RandomElement(0..180069748)
Next == UNCHANGED x
MixedInv == x[2] = 73
RoundedInv == x = 131625185
====
