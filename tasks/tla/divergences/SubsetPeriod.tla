---- MODULE SubsetPeriod ----
EXTENDS Naturals, Randomization, FiniteSets, TLC
ASSUME Cardinality(RandomSubset(10,1..11633913))=10
====
