---- MODULE UnaryInstance ----
VARIABLE x
M == INSTANCE UnaryModule WITH Op <- DOMAIN
Init == x = M!Keys
Next == UNCHANGED x
Inv == x = BOOLEAN
====
