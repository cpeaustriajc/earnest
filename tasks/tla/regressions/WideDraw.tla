---- MODULE WideDraw ----
EXTENDS TLC, Naturals
S == 1..2147483647
ASSUME RandomElement(S) \in S
ASSUME RandomElement(S \X S) \in S \X S
ASSUME RandomElement([x : S, y : S]) \in [x : S, y : S]
ASSUME RandomElement([1..3 -> S]) \in [1..3 -> S]
VARIABLE x
Init == x = 0
Next == UNCHANGED x
====
