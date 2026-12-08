---- MODULE JsonModule ----
EXTENDS Json, Naturals, TLC

ASSUME PrintT(ToJson(TRUE))
ASSUME PrintT(ToJson(FALSE))
ASSUME PrintT(ToJson(42))
ASSUME PrintT(ToJson("hi"))
ASSUME PrintT(ToJson(<<>>))
ASSUME PrintT(ToJson(<<1, "a", TRUE>>))
ASSUME PrintT(ToJson([a |-> 1, b |-> <<2, 3>>]))
ASSUME PrintT(ToJson({1, 2}))
ASSUME PrintT(ToJson((1 :> 10 @@ 3 :> 30)))
ASSUME PrintT(ToJson([i \in 1..2 |-> i * 10]))
ASSUME PrintT(ToJson([x \in {} |-> 1]))
ASSUME PrintT(ToJson([r |-> [k |-> {1, 2}], s |-> <<[x |-> TRUE], (2 :> "two")>>]))

ASSUME PrintT(ToJsonArray(<<>>))
ASSUME PrintT(ToJsonArray(<<1, "a", TRUE>>))
ASSUME PrintT(ToJsonArray({1, 2}))
ASSUME PrintT(ToJsonArray((1 :> 10 @@ 3 :> 30)))
ASSUME PrintT(ToJsonArray([i \in 1..2 |-> i * 10]))
ASSUME PrintT(ToJsonArray(<<[a |-> 1], {2, 3}>>))

ASSUME PrintT(ToJsonObject([a |-> 1, b |-> <<2, 3>>]))
ASSUME PrintT(ToJsonObject(<<>>))
ASSUME PrintT(ToJsonObject(<<1, "a", TRUE>>))
ASSUME PrintT(ToJsonObject((1 :> 10 @@ 3 :> 30)))
ASSUME PrintT(ToJsonObject([i \in 1..2 |-> i * 10]))
ASSUME PrintT(ToJsonObject([a |-> [b |-> (1 :> 2)], c |-> <<TRUE, "hi">>]))
====
