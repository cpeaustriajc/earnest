---- MODULE Constants ----
EXTENDS Naturals, TLC
CONSTANTS N, Names, Model, Other
ASSUME PrintT(N)
ASSUME PrintT(Names)
ASSUME PrintT(Model)
ASSUME PrintT({Model, Other})
ASSUME PrintT(Model = Other)
ASSUME PrintT([n \in Names |-> N])
====
