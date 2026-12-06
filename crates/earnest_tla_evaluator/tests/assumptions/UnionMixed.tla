---- MODULE UnionMixed ----
EXTENDS Integers, Sequences, FiniteSets, TLC
ASSUME {1} \cup {"a"} = {}
====
