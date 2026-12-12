---- MODULE SelectAndSortSeq ----
EXTENDS Sequences, Naturals, TLC

IsEven(x) == x % 2 = 0
Desc(a, b) == a > b

ASSUME PrintT(SelectSeq(<<>>, LAMBDA x : TRUE))
ASSUME PrintT(SelectSeq(<<1, 2, 3, 4>>, IsEven))
ASSUME PrintT(SelectSeq(<<1, 2, 3, 4>>, LAMBDA x : x > 2))
ASSUME PrintT(SelectSeq([i \in 1..3 |-> i], LAMBDA x : x /= 2))
ASSUME PrintT(SortSeq(<<>>, <))
ASSUME PrintT(SortSeq(<<3, 1, 2>>, <))
ASSUME PrintT(SortSeq(<<3, 1, 2>>, <=))
ASSUME PrintT(SortSeq(<<3, 1, 2>>, >))
ASSUME PrintT(SortSeq(<<3, 1, 2>>, Desc))
ASSUME PrintT(SortSeq(<<3, 1, 2>>, LAMBDA a, b : a > b))
ASSUME PrintT(SortSeq([i \in 1..3 |-> 4 - i], <))
ASSUME PrintT(SortSeq(<<[k |-> 1, v |-> "a"], [k |-> 1, v |-> "b"]>>, LAMBDA a, b : a.k < b.k))
ASSUME PrintT(SortSeq(<<[k |-> 1, v |-> "a"], [k |-> 1, v |-> "b"]>>, LAMBDA a, b : a.k <= b.k))
ASSUME PrintT(SortSeq(<<[k |-> 2, v |-> "c"], [k |-> 1, v |-> "a"], [k |-> 1, v |-> "b"]>>, LAMBDA a, b : a.k < b.k))
ASSUME PrintT(SortSeq(<<[k |-> 2, v |-> "c"], [k |-> 1, v |-> "a"], [k |-> 1, v |-> "b"]>>, LAMBDA a, b : a.k <= b.k))
====
