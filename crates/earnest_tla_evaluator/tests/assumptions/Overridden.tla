---- MODULE Overridden ----
EXTENDS Integers, Sequences, FiniteSets, TLC
ASSUME PrintT(<<[a |-> 1] \in [a : Nat], <<1, 2>> \in Nat \X Nat, {1} \in SUBSET Nat>>)
ASSUME PrintT(<<<<1, 2>> \in Seq(Nat), <<>> \in Seq({}), "ab" \in STRING>>)
ASSUME PrintT(<<Seq({1}), STRING, Nat>>)
ASSUME PrintT(<<1>> \in Seq(Nat) \X Nat)
ASSUME PrintT(1 \in Nat \cap {1})
ASSUME PrintT({1, 2} \cap Nat)
ASSUME PrintT(Nat = Int)
ASSUME PrintT(Seq({1}) = Seq({1}))
ASSUME PrintT(Nat \X {1} = Nat \X {1})
ASSUME PrintT(SUBSET Nat = SUBSET Nat)
ASSUME PrintT(Len("abc"))
====
