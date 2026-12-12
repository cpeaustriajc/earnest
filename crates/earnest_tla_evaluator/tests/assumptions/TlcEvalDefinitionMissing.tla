---- MODULE TlcEvalDefinitionMissing ----
EXTENDS TLCExt, TLC
ASSUME PrintT(TLCEvalDefinition("NoSuch"))
====
