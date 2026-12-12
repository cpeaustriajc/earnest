---- MODULE IgnoredArgument ----
VARIABLE x
Apply(Op(_), arg) == Op(arg)
Init == x = FALSE
Next == UNCHANGED x
Ignore(a) == TRUE
ASSUME Apply(Ignore, x)
====
