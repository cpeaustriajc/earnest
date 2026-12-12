---- MODULE OperatorForms ----
x ^+ == <<x>>
-. x == <<x, x>>
ASSUME \forall x \in BOOLEAN : \exists y \in BOOLEAN : x ^+ = ^+(y)
ASSUME -.(TRUE) = <<TRUE, TRUE>>
====
