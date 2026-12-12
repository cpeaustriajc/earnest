---- MODULE SequenceRelations ----
EXTENDS Naturals, Sequences, FiniteSets
VARIABLE x
ASSUME <<>> \in (Seq({1}) \cap Seq({TRUE}))
ASSUME <<>> \in (Seq({1..2147483647}) \cap Seq(SUBSET Nat))
Alphabets == SUBSET {0,1,2}
ASSUME \A s,t \in Alphabets :
         /\ (Seq(s) \subseteq Seq(t)) = (s \subseteq t)
         /\ Seq(s) \cap Seq(t) = Seq(s \cap t)
         /\ IsFiniteSet(Seq(s) \cap Seq(t)) = (s \cap t = {})
Init == x \in Seq({1}) \cap Seq({2})
Next == x' \in Seq(1..1000000000) \cap Seq(1000000001..2000000000)
Safe == /\ x = <<>>
        /\ Seq({1}) \subseteq Seq({1,2})
        /\ ~(Seq({1,2}) \subseteq Seq({1}))
        /\ ~(Seq({1}) \subseteq Seq({}))
        /\ Seq(1..1000000000) \subseteq Seq(0..2000000000)
        /\ IsFiniteSet(Seq({1}) \cap Seq({2}))
        /\ Seq({1}) \cap Seq({2}) = {<<>>}
        /\ Seq({1,2}) \cap Seq({2,3}) = Seq({2})
        /\ ~IsFiniteSet(Seq({1,2}) \cap Seq({2,3}))
====
