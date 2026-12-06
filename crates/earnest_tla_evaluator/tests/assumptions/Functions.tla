---- MODULE Functions ----
EXTENDS Naturals, TLC
f == [x \in 1..3 |-> x * x]
r == [a |-> 1, b |-> "two"]
ASSUME PrintT(f)
ASSUME PrintT(f[2])
ASSUME PrintT(DOMAIN f)
ASSUME PrintT([f EXCEPT ![2] = 0])
ASSUME PrintT([f EXCEPT ![2] = @ + 10, ![3] = @ * 2])
ASSUME PrintT(r)
ASSUME PrintT(r.b)
ASSUME PrintT(DOMAIN r)
ASSUME PrintT([r EXCEPT !.a = 5])
ASSUME PrintT([r EXCEPT !["a"] = 6])
ASSUME PrintT(<<1, "x", TRUE>>[2])
ASSUME PrintT([x \in {"p", "q"} |-> x])
ASSUME PrintT([x, y \in 1..2 |-> x + y])
ASSUME PrintT([x, y \in 1..2 |-> x + y][2, 1])
ASSUME PrintT([<<x, y>> \in {<<1, 2>>} |-> x])
ASSUME PrintT([[a |-> [b |-> 1]] EXCEPT !.a.b = 2])
ASSUME PrintT([x \in 1..2 |-> [y \in 1..2 |-> 0]][1])
ASSUME PrintT([[x \in 1..2 |-> [y \in 1..2 |-> 0]] EXCEPT ![1][2] = 7])
ASSUME PrintT(DOMAIN <<4, 5>>)
ASSUME PrintT([x \in {} |-> 1])
ASSUME PrintT(f = <<1, 4, 9>>)
====
