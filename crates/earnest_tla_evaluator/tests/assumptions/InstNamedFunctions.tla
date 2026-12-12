---- MODULE InstNamedFunctions ----
EXTENDS Naturals, TLC
R1 == INSTANCE InstRecHelper WITH N <- 4
R2 == INSTANCE InstRecHelper WITH N <- 10
ASSUME PrintT(<<R1!Plain[3], R1!Fact[4], R2!Plain[2], R1!Sum(3), R2!Sum(3)>>)
====
