---- MODULE Pretty ----
EXTENDS Integers, Sequences, TLC
ASSUME PrintT(SUBSET (1..5))
ASSUME PrintT([{1, 2, 3} -> {1, 2}])
ASSUME PrintT({1, 2, 3, 4, 5, 6, 7, 8} \X {1, 2, 3})
ASSUME PrintT([a : 1..3, b : 1..2, c : {"a long string value"}])
ASSUME PrintT([x \in 1..30 |-> x * 1000])
ASSUME PrintT([x \in {"alpha", "beta", "gamma", "delta", "epsilon", "zeta"} |-> <<x, x, x>>])
ASSUME PrintT([x \in {<<1, 2>>, <<3, 4>>, <<5, 6>>, <<7, 8>>, <<9, 10>>} |-> [y \in 1..3 |-> "a value string"]])
ASSUME PrintT(<<[a |-> 1, b |-> <<1, 2, 3>>], {"a much longer string that goes on", "and another one that is long too"}>>)
ASSUME PrintT([fieldnumberone |-> "the first value is long", fieldnumbertwo |-> [inner |-> "a nested record value", other |-> 1..10]])
ASSUME PrintT("a string that is longer than eighty columns, which TLC leaves on one line as it is")
ASSUME PrintT({"a \"quoted\" string", "with a much longer neighbour string beside it to pass the width"})
ASSUME PrintT((1 :> {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24}) @@ (-1 :> 2))
ASSUME PrintT(<<1..10, 11..20, 21..30, 31..40, 41..50, 51..60, 61..70, 71..80, 81..90, 91..100, -5>>)
ASSUME PrintT([[a |-> 1] EXCEPT !.a = [i \in 1..12 |-> <<i, "x">>]])
ASSUME Print({1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25}, <<"short">>)
====
