---- MODULE EmptySequenceSet ----
EXTENDS Naturals, Sequences, FiniteSets
VARIABLE x
Empty == Seq({})
Init == x \in Empty
Next == x' \in Seq(2..1)
Safe == /\ x = <<>>
        /\ Empty = {<<>>}
        /\ {<<>>} = Empty
        /\ Empty \subseteq {<<>>}
        /\ IsFiniteSet(Empty)
        /\ Cardinality(Empty) = 1
        /\ Cardinality(SUBSET Empty) = 2
        /\ Cardinality(Empty \X Empty) = 1
        /\ Cardinality([Empty -> Empty]) = 1
        /\ Cardinality([a : Empty]) = 1
        /\ UNION {Empty} = {<<>>}
        /\ \A s \in Empty : Len(s) = 0
        /\ ~IsFiniteSet(Seq({1}))
====
