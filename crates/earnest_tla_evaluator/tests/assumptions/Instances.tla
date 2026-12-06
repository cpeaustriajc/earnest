---- MODULE Instances ----
EXTENDS TLC
LOCAL INSTANCE Helper
INSTANCE Sequences
ASSUME PrintT(Double(4))
ASSUME PrintT(Len(<<1, 2>>))
====
