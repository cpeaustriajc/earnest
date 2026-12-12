---- MODULE BagOfAllNonBag ----
EXTENDS Bags, TLC
ASSUME PrintT(BagOfAll(LAMBDA x : x, 1))
====
