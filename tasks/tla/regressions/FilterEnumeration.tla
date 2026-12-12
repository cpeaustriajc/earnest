---- MODULE FilterEnumeration ----
EXTENDS Naturals, TLCExt
Positive == {n \in Nat : n > 0}
ASSUME 1 \in Positive
ASSUME AssertError("Attempted to enumerate { x \\in S : p(x) } when S:\nNat\nis not enumerable",
                   [{0} -> {}] = [Positive -> {}])
====
