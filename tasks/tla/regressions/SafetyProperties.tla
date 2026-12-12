---- MODULE SafetyProperties ----
EXTENDS Naturals, FiniteSets
VARIABLE x
Init == x = 0
Several == x \in 0..2
Next == x' = 1 - x
Zero == x = 0
Increasing == [][x' > x]_x
Decreasing == [][x' < x]_x
BadComparison == [][x' = "a"]_x
Alias == Decreasing
Both == Alias /\ [](x \in 0..1)
Identity(p) == p
Indirect == Identity([][x' < x]_x)
Mixed == Increasing /\ <>(x = 1)
Spec == Init /\ [][Next]_x
Conditional == Spec => Decreasing
Eq0(n) == n = 0
Apply(Op(_), n) == Op(n)
Leaves == IsFiniteSet({0}) /\ Apply(Eq0, x) /\ <>(x = 0)
Every == \A k \in {0} : Identity(Decreasing)
Bound(k) == [][x' < k]_x
Parametric == \A k \in {2, 1} : Bound(k)
====
