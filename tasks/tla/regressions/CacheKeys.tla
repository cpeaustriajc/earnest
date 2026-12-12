---- MODULE CacheKeys ----
EXTENDS Naturals, TLC, TLCExt
VARIABLE position
ASSUME TLCSet(1, 0)
Count(value) == IF TLCSet(1, TLCGet(1) + 1) THEN value ELSE 0
Cached(value) == TLCCache(Count(value), value)
Identity(value) == TLCEval(value)
Init == position = 0
Next == position' = 1
Inv == /\ Cached("A") = "A"
       /\ Cached("Ł") = "Ł"
       /\ Cached("A") = "A"
       /\ Identity(position) = position
       /\ TLCEval(position) = position
       /\ TLCGet(1) = 2
====
