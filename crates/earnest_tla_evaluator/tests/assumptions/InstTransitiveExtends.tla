---- MODULE InstTransitiveExtends ----
EXTENDS InstWrapper, TLC
ASSUME PrintT(<<LeafVal, LeafAdd(5), WrapperVal>>)
====
