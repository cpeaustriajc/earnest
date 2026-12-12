---- MODULE InstHigherOrder ----
EXTENDS Naturals, Sequences, TLC
Apply(Op(_), x) == Op(x)
A == INSTANCE InstBadMod
ASSUME PrintT(<<Apply(A!Add, 5), SelectSeq(<<5, 15, 20>>, A!IsPos)>>)
====
