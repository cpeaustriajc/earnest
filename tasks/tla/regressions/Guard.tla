---- MODULE Guard ----
VARIABLE x
Init == x \in BOOLEAN
Next == UNCHANGED x
Prop == IF x THEN <>x ELSE <>~x
Wrong == IF x THEN <>~x ELSE <>x
====
