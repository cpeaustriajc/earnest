---- MODULE LogicalArgument ----
EXTENDS TLC
Use(op(_,_), a, b) == op(a,b)
Fail == Assert(FALSE,"unexpected argument evaluation")
ASSUME Use(=>, FALSE, Fail)
ASSUME ~Use(/\, FALSE, Fail)
ASSUME Use(\/, TRUE, Fail)
ASSUME ~Use(=>, TRUE, FALSE)
ASSUME ~Use(\land, TRUE, FALSE)
ASSUME Use(\lor, FALSE, TRUE)
====
