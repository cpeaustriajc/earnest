---- MODULE SquareAndAngle ----
EXTENDS Naturals
VARIABLES x, y
Init == x = 0 /\ y = 0
StepX == x < 2 /\ x' = x + 1
StepY == y' = 1 - y
Next == [StepX]_x /\ <<StepY \/ UNCHANGED y>>_y
====
