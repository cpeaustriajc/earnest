---- MODULE Tracks ----
EXTENDS TLC, Naturals, _Possible
VARIABLE x
Init == x = 0
Next == x' \in {0,1,2}
StateLimit == x < 2
EdgeLimit == x' = 0
Seen == x \in Nat
Edge == x' \in Nat
Check == _Counts["Seen"] = 3 /\ _Counts["Edge"] = 1
====
