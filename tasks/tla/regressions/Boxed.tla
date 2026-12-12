---- MODULE Boxed ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Next == x' = x + 1
Limit == x < 3
Inv == x <= 2
Safe == []Inv
Inline == [](x < 2)
One == TRUE
Same == x = x
====
