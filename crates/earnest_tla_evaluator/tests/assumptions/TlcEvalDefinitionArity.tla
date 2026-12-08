---- MODULE TlcEvalDefinitionArity ----
EXTENDS TLCExt, TLC
F(x) == x
ASSUME PrintT(TLCEvalDefinition("F"))
====
