---- MODULE SpecBindings ----
EXTENDS TLC, Integers, FiniteSets
VARIABLE x
Init == x=0
Pair(i,j) == x'=i+j
Shared == \E i,j \in 1..2: Pair(i,j)
Negative == \E i \in -1..1: Pair(i,1)
Tup == \E <<i,j>> \in {<<1,0>>,<<2,3>>}: Pair(i,j)
Ranges == \E i \in 1..2: \E j \in 1..i: Pair(i,j)
Empty == \E i \in 3..2: Pair(i,0)
Actions == TLCGet("spec").actions
Contexts == {<<a.context.i,a.context.j>> : a \in Actions}
CheckShared == Contexts = {<<1,1>>,<<1,2>>,<<2,1>>,<<2,2>>}
CheckNegative == Contexts = {<<-1,1>>,<<0,1>>,<<1,1>>}
CheckTup == Contexts = {<<1,0>>,<<2,3>>}
CheckRanges == Contexts = {<<1,1>>,<<2,1>>,<<2,2>>}
CheckEmpty == {a.name : a \in Actions} = {"Empty"}
====
