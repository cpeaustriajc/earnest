---- MODULE InstAssumeIgnored ----
EXTENDS Integers, TLC
I == INSTANCE InstAssumeHelper WITH N <- 0
INSTANCE InstAssumeHelper WITH N <- -1
ASSUME PrintT(<<I!PlusOne, PlusOne>>)
====
