---- MODULE BagCardZeroCount ----
EXTENDS Bags, TLC
ASSUME PrintT(BagCardinality(1 :> 0))
====
