---- MODULE Seeded ----
EXTENDS TLC, Naturals
VARIABLE x
Init == x = <<0,0,0>>
Next == x' = <<x[1]+1,RandomElement(0..100),RandomElement({7,3,8,11})>>
Inv == x[1] < 4
====
