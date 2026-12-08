---- MODULE TlcRegistersAndExt ----
EXTENDS TLC, TLCExt, Naturals, Integers, FiniteSets, Randomization

LocalHelper == 99

ASSUME PrintT(TLCSet(0, 10) /\ TLCGet(0) = 10)
ASSUME PrintT(TLCSet(1, "hi") /\ TLCGet(1) = "hi")
ASSUME PrintT(TLCSet("s:k", 7) /\ TLCGet("s:k") = 7)
ASSUME PrintT(TLCGetOrDefault(99, 5) = 5)
ASSUME PrintT(TLCGetOrDefault(0, 5) = 10)
ASSUME PrintT(TLCGetOrDefault("s:missing", 3) = 3)
ASSUME PrintT(TLCGetOrDefault("s:k", 3) = 7)
ASSUME PrintT(TLCGetAndSet(2, +, 3, 10) = 10 /\ TLCGet(2) = 13)
ASSUME PrintT(TLCNoOp(42) = 42)
ASSUME PrintT(TLCModelValue("m_1"))
ASSUME PrintT(TLCModelValue("m_1") = TLCModelValue("m_1"))
ASSUME PrintT(TLCModelValue("m_1") # TLCModelValue("m_2"))
ASSUME PrintT(TLCFP(1) \in Int /\ TLCFP({1, 2}) = TLCFP(1..2) /\ TLCFP(<<1, 2>>) = TLCFP([i \in 1..2 |-> i]))
ASSUME PrintT(TLCEvalDefinition("LocalHelper") = 99)
ASSUME PrintT(AssertEq(1, 1))
ASSUME PrintT(AssertError("The second argument of \\div is 0.", 1 \div 0))
ASSUME PrintT(JavaTime \in Nat)
ASSUME PrintT(RandomElement({42}) = 42)
ASSUME PrintT(RandomElement(1..5) \in 1..5)
ASSUME PrintT(RandomElement([a : {1}, b : {2}]) = [a |-> 1, b |-> 2])
ASSUME PrintT(Cardinality(RandomSubset(2, 1..4)) = 2 /\ RandomSubset(2, 1..4) \subseteq 1..4)
ASSUME PrintT(\A subset \in RandomSetOfSubsets(3, 1, 1..3) : subset \subseteq 1..3)
====
