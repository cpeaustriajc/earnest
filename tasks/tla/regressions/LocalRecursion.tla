---- MODULE LocalRecursion ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Next == x' = (x + 1) % 4
Parity(n) ==
  LET RECURSIVE Even(_), Odd(_)
      Even(i) == IF i = 0 THEN TRUE ELSE Odd(i - 1)
      Odd(i) == IF i = 0 THEN FALSE ELSE Even(i - 1)
  IN Even(n)
Inv == Parity(x) = (x % 2 = 0)
====
