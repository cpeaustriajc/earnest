---- MODULE _Possible ----
LOCAL INSTANCE TLC
_Counts == TLCGet("all:named")["s:_possible"][1]
_CheckName(name) == name \in DOMAIN _Counts /\ _Counts[name] /= 0
_PrintCounts == PrintT(_Counts)
====
