---- MODULE PermutationsAndAny ----
EXTENDS TLC, FiniteSets, Naturals

ASSUME PrintT(Permutations({}))
ASSUME PrintT(Permutations({1}))
ASSUME PrintT(Permutations({1, 2}))
ASSUME PrintT(Permutations({1, 2, 3}))
ASSUME PrintT(1 \in Any)
ASSUME PrintT("a" \in Any)
ASSUME PrintT(Nat \in Any)
ASSUME PrintT(IsFiniteSet(Any))
ASSUME PrintT(ToString(Any))
ASSUME PrintT(TLCEval(1..3))
ASSUME PrintT(TLCEval(SUBSET {1, 2}))
ASSUME PrintT(TLCEval(<<1, 2>>))
ASSUME PrintT(TLCEval([a |-> 1]))
ASSUME PrintT(TLCEval(42))
====
