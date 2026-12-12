---- MODULE RecursiveCache ----
EXTENDS TLC
VARIABLE x
Init == x=FALSE
Next == x'=~x
Read == LET RECURSIVE F(_), G(_)
            F(i) == G(i)
            G(i) == IF i THEN F(FALSE) ELSE x
        IN F(FALSE)
Inv == (x=x) /\ (TLCEval(Read)=FALSE)
====
