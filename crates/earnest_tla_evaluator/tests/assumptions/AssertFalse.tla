---- MODULE AssertFalse ----
EXTENDS TLC
ASSUME Assert(FALSE, <<"why", 1>>)
====
