---- MODULE SelectedInner ----
EXTENDS Naturals
CONSTANT C
Pick(n) == <<C+n, 1>>
THEOREM Fact == truth :: TRUE
Select(n) == LET Local(k) == C + k IN 1 + (body :: Local(n))
====
