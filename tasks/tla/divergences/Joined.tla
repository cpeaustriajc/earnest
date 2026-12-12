---- MODULE Joined ----
VARIABLE z
M == INSTANCE Split WITH x <- z, y <- z
Init == z=0
Next == M!Step
Safe == z=0
====
