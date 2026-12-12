---- MODULE DeferredView ----
EXTENDS Integers
VARIABLES f, positive, key, i
Init == \E offset \in 1..2 :
          /\ key = offset
          /\ i = 0
          /\ f = [n \in Nat |-> n * n + offset]
          /\ positive = {n \in Int : n > offset}
Next == /\ i < 3
        /\ i' = i+1
        /\ UNCHANGED <<f,positive,key>>
View == <<key,i>>
Inv == /\ f[i] = i*i + key
       /\ DOMAIN f = Nat
       /\ key \notin positive
       /\ key + 1 \in positive
       /\ -1 \notin positive
       /\ key+1 \in {n \in positive : n > key}
       /\ [n \in positive |-> n][key+1] = key+1
====
