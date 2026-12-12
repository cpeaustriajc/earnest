---- MODULE HigherAction ----
VARIABLE flag
Init == flag = TRUE
Next == flag' = ~flag
Pass(condition) == condition
Apply(operator(_)) == operator([][flag']_flag)
Prop == Apply(Pass)
====
