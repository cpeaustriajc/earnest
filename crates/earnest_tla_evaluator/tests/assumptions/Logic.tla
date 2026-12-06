---- MODULE Logic ----
EXTENDS Naturals, TLC
F(x) == x * 2
G(Op(_), y) == Op(y) + 1
RECURSIVE Fact(_)
Fact(n) == IF n = 0 THEN 1 ELSE n * Fact(n - 1)
fib[n \in 0..10] == IF n < 2 THEN n ELSE fib[n - 1] + fib[n - 2]
ASSUME PrintT(TRUE /\ FALSE)
ASSUME PrintT(TRUE \/ FALSE)
ASSUME PrintT(~TRUE)
ASSUME PrintT(FALSE => TRUE)
ASSUME PrintT(TRUE <=> FALSE)
ASSUME PrintT(1 = 1)
ASSUME PrintT(1 # 2)
ASSUME PrintT(1 /= 1)
ASSUME PrintT(IF 1 < 2 THEN "yes" ELSE "no")
ASSUME PrintT(CASE 1 > 2 -> "a" [] 2 > 1 -> "b" [] OTHER -> "c")
ASSUME PrintT(CASE 1 > 2 -> "a" [] OTHER -> "c")
ASSUME PrintT(LET a == 3 b(c) == c + a IN b(4))
ASSUME PrintT(F(21))
ASSUME PrintT(G(F, 5))
ASSUME PrintT(G(LAMBDA z : z * 10, 5))
ASSUME PrintT(Fact(5))
ASSUME PrintT(fib[10])
ASSUME PrintT(\A x \in 1..3 : x > 0)
ASSUME PrintT(\E x \in 1..3 : x > 2)
ASSUME PrintT(\A x \in {} : FALSE)
ASSUME PrintT(\E x, y \in 1..3 : x + y = 6)
ASSUME PrintT(\A <<x, y>> \in {<<1, 2>>, <<3, 4>>} : x < y)
ASSUME PrintT(CHOOSE x \in 1..10 : x * x > 20)
ASSUME PrintT(CHOOSE x \in {"zz", "aa"} : TRUE)
ASSUME PrintT(FALSE /\ (1 \div 0 = 1))
ASSUME PrintT(TRUE \/ (1 \div 0 = 1))
ASSUME PrintT(FALSE => (1 \div 0 = 1))
ASSUME PrintT(/\ TRUE
              /\ \/ FALSE
                 \/ TRUE)
====
