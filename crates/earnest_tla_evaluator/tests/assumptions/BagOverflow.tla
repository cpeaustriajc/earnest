---- MODULE BagOverflow ----
EXTENDS Bags, Naturals, TLC
ASSUME PrintT((1 :> 2147483647) (+) (1 :> 1))
====
