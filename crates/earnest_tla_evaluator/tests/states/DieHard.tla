---- MODULE DieHard ----
EXTENDS Naturals
VARIABLES big, small
Init == big = 0 /\ small = 0
FillSmall == small' = 3 /\ UNCHANGED big
FillBig == big' = 5 /\ UNCHANGED small
EmptySmall == small' = 0 /\ UNCHANGED big
EmptyBig == big' = 0 /\ UNCHANGED small
SmallToBig ==
    IF big + small <= 5
    THEN big' = big + small /\ small' = 0
    ELSE big' = 5 /\ small' = small - (5 - big)
BigToSmall ==
    IF big + small <= 3
    THEN small' = big + small /\ big' = 0
    ELSE small' = 3 /\ big' = big - (3 - small)
Next ==
    \/ FillSmall
    \/ FillBig
    \/ EmptySmall
    \/ EmptyBig
    \/ SmallToBig
    \/ BigToSmall
====
