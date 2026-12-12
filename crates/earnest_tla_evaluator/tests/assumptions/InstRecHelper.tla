---- MODULE InstRecHelper ----
EXTENDS Naturals
CONSTANT N
Fact[n \in 0..N] == IF n = 0 THEN 1 ELSE n * Fact[n - 1]
Plain[n \in 1..N] == n * 2
RECURSIVE Sum(_)
Sum(n) == IF n = 0 THEN N ELSE n + Sum(n - 1)
====
