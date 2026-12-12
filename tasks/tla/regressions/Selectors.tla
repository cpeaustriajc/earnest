---- MODULE Selectors ----
EXTENDS Naturals
VARIABLE x
Pair(a) == <<a, x'>>
Pick == Pair(3)!1
ASSUME Pair(7)!<< = 7
Body(a) == \A i \in {}: mark(i) :: LET Twice(n) == 2 * n IN Twice(a) + i
ASSUME Body(4)!mark(3) = 11
ASSUME Body(4)!(3)!1!>> = 3
ASSUME Body(4)!(3)!Twice(8) = 16
Add(f(_,_)) == f(4,3)
ASSUME Add(Body!@) = 11
Guard == [12]_x
ASSUME Guard!1 = 12
Init == x = Pick
Next == x' = x + 1
Inv == x < 4
====
