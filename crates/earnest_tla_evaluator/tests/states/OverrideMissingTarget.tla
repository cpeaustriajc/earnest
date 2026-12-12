---- MODULE OverrideMissingTarget ----
CONSTANT C
VARIABLE x
Init == x = C
Next == UNCHANGED x
====
