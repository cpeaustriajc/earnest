---- MODULE ComplexValues ----
EXTENDS Naturals, Sequences, FiniteSets, TLC
VARIABLES f, r
Init ==
    /\ f = <<1, 2>>
    /\ r = [a |-> 1, b |-> {"x", "y"}]
Next ==
    \/ (f' = [i \in 1..2 |-> i] /\ r' = [r EXCEPT !.a = @])
    \/ (r.a = 1 /\ f' = (1 :> 1 @@ 2 :> 2) /\ r' = [r EXCEPT !.a = Cardinality(r.b), !.b = Append(<<1>>, 2)])
    \/ (f' = <<>> /\ r' = [a |-> 0, b |-> (1 :> 10 @@ 3 :> 30)])
    \/ (f' = [k \in {"p", "q"} |-> Len(<<"u">>)] /\ r' = [a |-> 0, b |-> SUBSET {1}])
====
