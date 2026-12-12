---- MODULE EmptyFilter ----
EXTENDS Naturals, FiniteSets
Empty == {n \in Nat : FALSE}
ASSUME IsFiniteSet(Empty)
ASSUME Empty = {}
ASSUME Cardinality(Empty \cup {1}) = 1
ASSUME UNION {Empty} = {}
VARIABLE x
Init == x = 0
Next == UNCHANGED x
====
