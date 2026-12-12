---- MODULE SelectScope ----
EXTENDS Naturals
A == INSTANCE SelectedInner WITH C <- 2
B == INSTANCE SelectedInner WITH C <- 9
ASSUME A!Pick(3)!1 = 5
ASSUME B!Pick(4)!1 = 13
ASSUME A!Fact!truth
ASSUME B!Select(3)!body = 12
ASSUME B!Select(3)!body!1 = 3
====
