---- MODULE UnaryOperators ----
VARIABLE x
Apply(Op(_), arg) == Op(arg)
ASSUME Apply(SUBSET, {TRUE}) = {{}, {TRUE}}
ASSUME Apply(UNION, {{TRUE}, {FALSE}}) = BOOLEAN
ASSUME Apply(DOMAIN, [i \in BOOLEAN |-> i]) = BOOLEAN
Init == x = FALSE
Next == UNCHANGED x
Stable == [][Apply(UNCHANGED, x) /\ Apply(', x) = x]_x
====
