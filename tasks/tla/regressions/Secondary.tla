---- MODULE Secondary ----
EXTENDS TLC
VARIABLE x
Init == x = 0
Next == x' = 1
Zero == x = 0
Post == Assert(FALSE,"failed")
====
